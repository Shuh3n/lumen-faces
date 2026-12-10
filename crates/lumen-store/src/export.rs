//! `ExportStore` for SQLite: the persisted, resumable export plan (schema v3, person ids relaxed in v4).

use std::path::PathBuf;

use lumen_core::content_key::ContentKey;
use lumen_core::export::{
    EXPORT_MAX_ATTEMPTS, ExportCounts, ExportItem, ExportKind, ExportPhoto, ExportRun, ExportRunId,
    ExportStatus, ExportStore, NewExportItem,
};
use lumen_core::ids::{PersonId, PhotoId, RootId};
use lumen_core::ports::StoreError;
use rusqlite::{OptionalExtension, Row, params};

use crate::error::{backend, db};
use crate::queries as q;
use crate::store::{SqliteStore, conv, now, to_i64};

fn run_from_row(r: &Row<'_>) -> rusqlite::Result<ExportRun> {
    Ok(ExportRun {
        id: ExportRunId(r.get(0)?),
        out_dir: r.get(1)?,
        options: r.get(2)?,
        created_at: r.get(3)?,
        finished_at: r.get(4)?,
    })
}

fn item_from_row(r: &Row<'_>) -> rusqlite::Result<ExportItem> {
    let kind: String = r.get(3)?;
    let status: String = r.get(8)?;
    Ok(ExportItem {
        id: r.get(0)?,
        run: ExportRunId(r.get(1)?),
        person: PersonId(r.get(2)?),
        kind: ExportKind::parse(&kind)
            .ok_or_else(|| conv(&backend(format!("unknown export kind {kind:?}"))))?,
        seq: r.get(4)?,
        target_path: r.get(5)?,
        payload: r.get(6)?,
        fingerprint: r.get(7)?,
        status: ExportStatus::parse(&status)
            .ok_or_else(|| conv(&backend(format!("unknown export status {status:?}"))))?,
        attempts: r.get(9)?,
        error: r.get(10)?,
    })
}

impl ExportStore for SqliteStore {
    fn export_people(&self) -> Result<Vec<(PersonId, String)>, StoreError> {
        Ok(self.people()?.into_iter().map(|p| (p.id, p.name)).collect())
    }

    fn exportable_photos(&self, person: PersonId) -> Result<Vec<ExportPhoto>, StoreError> {
        self.read(|conn| {
            conn.prepare(q::EXPORT_PHOTOS_OF_PERSON)
                .map_err(db("read exportable photos"))?
                .query_map([person.0], |r| {
                    let key: Vec<u8> = r.get(1)?;
                    let key: [u8; 32] = key
                        .try_into()
                        .map_err(|_| conv(&backend("content_key is not 32 bytes")))?;
                    Ok(ExportPhoto {
                        photo_id: PhotoId(r.get(0)?),
                        content_key: ContentKey::from_bytes(key),
                        root_id: RootId(r.get(2)?),
                        rel_path: r.get(3)?,
                    })
                })
                .map_err(db("read exportable photos"))?
                .collect::<Result<_, _>>()
                .map_err(db("read exportable photo row"))
        })
    }

    fn export_root_paths(&self) -> Result<Vec<(RootId, PathBuf)>, StoreError> {
        Ok(self.roots()?.into_iter().map(|r| (r.id, r.path)).collect())
    }

    fn open_export_run(
        &self,
        out_dir: &str,
        options: &str,
    ) -> Result<Option<ExportRun>, StoreError> {
        self.read(|conn| {
            conn.query_row(q::EXPORT_RUN_OPEN, params![out_dir, options], run_from_row)
                .optional()
                .map_err(db("read export run"))
        })
    }

    fn previous_export_fingerprint(
        &self,
        out_dir: &str,
        target_path: &str,
    ) -> Result<Option<String>, StoreError> {
        self.read(|conn| {
            conn.query_row(
                q::EXPORT_PREVIOUS_FINGERPRINT,
                params![out_dir, target_path],
                |r| r.get(0),
            )
            .optional()
            .map_err(db("read previous export"))
        })
    }

    fn create_export_run(
        &self,
        out_dir: &str,
        options: &str,
        items: Vec<NewExportItem>,
    ) -> Result<ExportRun, StoreError> {
        self.write(|tx| {
            let at = now();
            tx.execute(q::EXPORT_RUNS_SUPERSEDE, params![out_dir, at])
                .map_err(db("supersede export runs"))?;
            tx.execute(q::EXPORT_RUN_INSERT, params![out_dir, options, at])
                .map_err(db("create export run"))?;
            let id = tx.last_insert_rowid();
            {
                let mut insert = tx
                    .prepare(q::EXPORT_ITEM_INSERT)
                    .map_err(db("prepare export item insert"))?;
                for item in &items {
                    let status = if item.already_done {
                        ExportStatus::Done
                    } else {
                        ExportStatus::Pending
                    };
                    insert
                        .execute(params![
                            id,
                            item.person.0,
                            item.kind.as_str(),
                            item.seq,
                            item.target_path,
                            item.payload,
                            item.fingerprint,
                            status.as_str(),
                        ])
                        .map_err(db("insert export item"))?;
                }
            }
            tx.query_row(q::EXPORT_RUN_GET, [id], run_from_row)
                .map_err(db("read new export run"))
        })
    }

    fn retry_failed_export_items(&self, run: ExportRunId) -> Result<usize, StoreError> {
        self.write(|tx| {
            tx.execute(q::EXPORT_ITEMS_RETRY, params![run.0, EXPORT_MAX_ATTEMPTS])
                .map_err(db("retry failed export items"))
        })
    }

    fn pending_export_items(
        &self,
        run: ExportRunId,
        after: Option<i64>,
        limit: usize,
    ) -> Result<Vec<ExportItem>, StoreError> {
        self.read(|conn| {
            conn.prepare(q::EXPORT_ITEMS_PENDING)
                .map_err(db("read pending export items"))?
                .query_map(
                    params![run.0, after.unwrap_or(i64::MIN), to_i64(limit)],
                    item_from_row,
                )
                .map_err(db("read pending export items"))?
                .collect::<Result<_, _>>()
                .map_err(db("read export item row"))
        })
    }

    fn mark_export_item_done(&self, item: i64) -> Result<(), StoreError> {
        self.write(|tx| {
            tx.execute(q::EXPORT_ITEM_DONE, [item])
                .map_err(db("mark export item done"))?;
            Ok(())
        })
    }

    fn mark_export_item_failed(&self, item: i64, error: &str) -> Result<(), StoreError> {
        self.write(|tx| {
            tx.execute(q::EXPORT_ITEM_FAILED, params![item, error])
                .map_err(db("mark export item failed"))?;
            Ok(())
        })
    }

    fn export_counts(&self, run: ExportRunId) -> Result<ExportCounts, StoreError> {
        self.read(|conn| {
            let mut stmt = conn
                .prepare(q::EXPORT_COUNTS)
                .map_err(db("count export items"))?;
            let rows = stmt
                .query_map([run.0], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                })
                .map_err(db("count export items"))?;
            let mut c = ExportCounts::default();
            for row in rows {
                let (status, n) = row.map_err(db("read export counts"))?;
                let n = usize::try_from(n).unwrap_or(0);
                match ExportStatus::parse(&status) {
                    Some(ExportStatus::Pending) => c.pending = n,
                    Some(ExportStatus::Done) => c.done = n,
                    Some(ExportStatus::Failed) => c.failed = n,
                    None => return Err(backend(format!("unknown export status {status:?}"))),
                }
            }
            Ok(c)
        })
    }

    fn export_items(&self, run: ExportRunId) -> Result<Vec<ExportItem>, StoreError> {
        self.read(|conn| {
            conn.prepare(q::EXPORT_ITEMS_ALL)
                .map_err(db("read export items"))?
                .query_map([run.0], item_from_row)
                .map_err(db("read export items"))?
                .collect::<Result<_, _>>()
                .map_err(db("read export item row"))
        })
    }

    fn finish_export_run(&self, run: ExportRunId) -> Result<(), StoreError> {
        self.write(|tx| {
            tx.execute(q::EXPORT_RUN_FINISH, params![run.0, now()])
                .map_err(db("finish export run"))?;
            Ok(())
        })
    }
}
