import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft, ChevronRight, Share2, Undo2, UserX } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { api, type GalleryItemDto, type PersonDto, type ProjectSummary } from "../../api";
import { ErrorBanner } from "../../components/error-banner";
import { AnimatedList, Reveal } from "../../components/motion";
import { Thumb } from "../../components/thumb";
import { Button } from "../../components/ui/button";
import { Callout } from "../../components/ui/callout";
import { Spinner } from "../../components/ui/spinner";
import { toUserError } from "../../lib/errors";
import { useJobStore } from "../../state/job-store";
import { queryKeys, refreshSummary } from "../../state/queries";
import { useShareStore } from "../../state/share-store";
import { RemovePersonButton } from "./RemovePersonButton";

const PAGE_SIZE = 24;

interface PeopleGalleryScreenProps {
  onLeave: () => void;
}

/** Everyone in the project; choosing a person shows the photos where they appear. */
export function PeopleGalleryScreen({ onLeave }: PeopleGalleryScreenProps) {
  const { t } = useTranslation();
  const [selected, setSelected] = useState<PersonDto | null>(null);
  const [returnedFrom, setReturnedFrom] = useState<number | null>(null);
  // Said on the list after a person was removed, since their own page is gone.
  const [removedName, setRemovedName] = useState<string | null>(null);

  const back = useCallback(() => {
    if (selected) {
      setReturnedFrom(selected.id);
      setSelected(null);
    } else {
      onLeave();
    }
  }, [selected, onLeave]);

  // Escape steps back: from a person to the list, from the list to the results.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.repeat || event.defaultPrevented) return;
      event.preventDefault();
      back();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [back]);

  return (
    <div className="flex min-h-screen flex-col">
      <header className="border-b border-border bg-surface">
        <div className="mx-auto flex min-h-16 max-w-5xl flex-wrap items-center gap-x-4 gap-y-2 px-4 py-2">
          <Button variant="ghost" onClick={onLeave}>
            <ArrowLeft aria-hidden />
            {t("peopleGallery.back")}
          </Button>
          <p className="font-bold">{t("peopleGallery.title")}</p>
          <Reveal show={Boolean(selected)}>
            <Button variant="ghost" onClick={back}>
              <ChevronRight aria-hidden className="rotate-180" />
              {t("peopleGallery.allPeople")}
            </Button>
          </Reveal>
        </div>
      </header>
      <main className="mx-auto w-full max-w-5xl flex-1 space-y-6 px-4 py-6 sm:py-8">
        {selected ? (
          <PersonPhotos
            person={selected}
            onLeave={onLeave}
            onRemoved={() => {
              setRemovedName(selected.name);
              setSelected(null);
            }}
          />
        ) : (
          <PeopleList onSelect={setSelected} focusPerson={returnedFrom} removedName={removedName} />
        )}
      </main>
    </div>
  );
}

// ------------------------------------------------------------------- people

function PeopleList({
  onSelect,
  focusPerson,
  removedName,
}: {
  onSelect: (person: PersonDto) => void;
  focusPerson: number | null;
  removedName: string | null;
}) {
  const { t } = useTranslation();
  const people = useQuery({ queryKey: queryKeys.people, queryFn: api.peopleList, retry: false });
  const heading = useRef<HTMLHeadingElement>(null);
  const list = useRef<HTMLElement>(null);

  // Coming back from a person: focus that person's card. First time: the heading.
  useEffect(() => {
    if (!people.data) return;
    const card = focusPerson === null ? null : list.current?.querySelector<HTMLElement>(`[data-person="${focusPerson}"]`);
    (card ?? heading.current)?.focus({ preventScroll: false });
  }, [people.data, focusPerson]);

  return (
    <section aria-labelledby="people-heading" className="space-y-6">
      <h1 id="people-heading" ref={heading} tabIndex={-1} className="text-2xl font-bold outline-offset-8 sm:text-3xl">
        {t("peopleGallery.heading")}
      </h1>
      <Reveal show={Boolean(removedName)}>
        {removedName && <Callout tone="success">{t("peopleGallery.remove.done", { name: removedName })}</Callout>}
      </Reveal>
      <Reveal show={people.isPending}>
        <p className="flex items-center gap-2 font-semibold" role="status">
          <Spinner className="size-5" />
          {t("common.loading")}
        </p>
      </Reveal>
      <Reveal show={people.isError}>
        <ErrorBanner error={toUserError(people.error)} actionLabel={t("common.retry")} onAction={() => void people.refetch()} />
      </Reveal>
      <Reveal show={people.data?.length === 0}>
        <p className="text-muted">{t("peopleGallery.empty")}</p>
      </Reveal>
      <AnimatedList
        listRef={list}
        className="grid grid-cols-[repeat(auto-fill,minmax(15rem,1fr))] gap-4"
        layout="tile"
        items={people.data ?? []}
        keyOf={(person) => person.id}
        renderItem={(person) => (
              <button
                type="button"
                data-person={person.id}
                aria-label={t("peopleGallery.openPerson", { name: person.name })}
                onClick={() => onSelect(person)}
                className="flex min-h-24 w-full items-center gap-4 rounded-lg border-2 border-border bg-surface p-3 text-left shadow-card transition-interactive press lift hover:border-primary hover:bg-primary-soft hover:shadow-[0_8px_20px_-8px_color-mix(in_srgb,var(--primary)_45%,transparent)]"
              >
                <Thumb
                  kind="face"
                  id={person.representativeFaceId ?? null}
                  alt=""
                  missingLabel={t("peopleGallery.faceAlt", { name: person.name })}
                  className="size-20 shrink-0 rounded-full border-2 border-border"
                />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-lg font-bold">{person.name}</span>
                  <span className="block text-muted">
                    {t("peopleGallery.photoCount", { count: person.photoCount })}
                  </span>
                </span>
                <ChevronRight aria-hidden className="size-6 shrink-0 text-muted" />
              </button>
        )}
      />
    </section>
  );
}

// ------------------------------------------------------------------- photos

function PersonPhotos({
  person,
  onLeave,
  onRemoved,
}: {
  person: PersonDto;
  onLeave: () => void;
  /** The person was removed from the project: their page no longer exists. */
  onRemoved: () => void;
}) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const heading = useRef<HTMLHeadingElement>(null);
  // Photos taken out in this visit: hidden at once, so the grid never jumps while it saves.
  const [removed, setRemoved] = useState<Set<number>>(new Set());
  const [lastRemoved, setLastRemoved] = useState<number | null>(null);
  const [problem, setProblem] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [removeFailed, setRemoveFailed] = useState(false);

  async function removePerson() {
    setRemoving(true);
    setRemoveFailed(false);
    useJobStore.getState().dispatch({ type: "job-started", job: "privacy" });
    try {
      await api.deletePerson(person.id);
      // The faces were sorted again by the backend: every list that showed them is out of date.
      void client.invalidateQueries({ queryKey: queryKeys.people });
      void client.invalidateQueries({ queryKey: queryKeys.review });
      void client.invalidateQueries({ queryKey: ["export-preview"] });
      void refreshSummary(client);
      onRemoved();
    } catch {
      setRemoveFailed(true);
    } finally {
      useJobStore.getState().dispatch({ type: "job-ended", job: "privacy" });
      setRemoving(false);
    }
  }

  useEffect(() => {
    heading.current?.focus();
  }, []);

  const photos = useInfiniteQuery({
    queryKey: queryKeys.gallery(person.id),
    queryFn: ({ pageParam }) => api.personGallery(person.id, pageParam, PAGE_SIZE),
    initialPageParam: 0,
    getNextPageParam: (last, pages) => {
      const loaded = pages.reduce((sum, page) => sum + page.items.length, 0);
      return loaded < last.total ? loaded : undefined;
    },
    retry: false,
    // Never reuse an old list: its offsets would not match the photos that were taken out.
    gcTime: 0,
    staleTime: 0,
  });

  const items: GalleryItemDto[] = (photos.data?.pages ?? [])
    .flatMap((page) => page.items)
    .filter((item) => !removed.has(item.faceId));
  const total = Math.max((photos.data?.pages[0]?.total ?? 0) - removed.size, 0);

  const afterChange = () => {
    void client.invalidateQueries({ queryKey: queryKeys.people });
    void refreshSummary(client);
  };

  const remove = useMutation({
    scope: { id: "gallery-decisions" },
    mutationFn: (faceId: number) => api.decideFace(faceId, { kind: "reject" }),
    onError: (_failure, faceId) => {
      setRemoved((now) => new Set([...now].filter((id) => id !== faceId)));
      setLastRemoved(null);
      setProblem(true);
    },
    onSettled: afterChange,
  });

  const undo = useMutation({
    scope: { id: "gallery-decisions" },
    mutationFn: (_faceId: number) => api.undoDecisions(1),
    onError: (_failure, faceId) => {
      setRemoved((now) => new Set(now).add(faceId));
      setProblem(true);
    },
    onSettled: afterChange,
  });

  function takeOut(faceId: number) {
    setProblem(false);
    setRemoved((now) => new Set(now).add(faceId));
    setLastRemoved(faceId);
    remove.mutate(faceId);
  }

  function putBack() {
    if (lastRemoved === null) return;
    const faceId = lastRemoved;
    setProblem(false);
    setRemoved((now) => new Set([...now].filter((id) => id !== faceId)));
    setLastRemoved(null);
    undo.mutate(faceId);
  }

  // Loads the next photos when the end of the grid comes into view.
  const sentinel = useRef<HTMLDivElement>(null);
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = photos;
  useEffect(() => {
    const node = sentinel.current;
    if (!node || !hasNextPage || typeof IntersectionObserver === "undefined") return;
    const watcher = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting) && !isFetchingNextPage) void fetchNextPage();
      },
      { rootMargin: "400px" },
    );
    watcher.observe(node);
    return () => watcher.disconnect();
  }, [hasNextPage, isFetchingNextPage, fetchNextPage, items.length]);

  return (
    <section aria-labelledby="person-heading" className="space-y-6">
      <div className="flex flex-wrap items-center gap-4">
        <Thumb
          kind="face"
          id={person.representativeFaceId ?? null}
          alt=""
          missingLabel={t("peopleGallery.faceAlt", { name: person.name })}
          className="size-20 shrink-0 rounded-full border-2 border-border"
        />
        <div>
          <h1 id="person-heading" ref={heading} tabIndex={-1} className="text-2xl font-bold outline-offset-8 sm:text-3xl">
            {t("peopleGallery.personHeading", { name: person.name })}
          </h1>
          <p className="text-muted">{t("peopleGallery.photoCount", { count: total })}</p>
        </div>
        {total > 0 && (
          <Button
            className="sm:ml-auto"
            onClick={() => {
              // Back on the project home, the share step opens with only this person chosen.
              const name = client.getQueryData<ProjectSummary>(queryKeys.summary)?.name ?? "";
              useShareStore.getState().exportOnly({ id: person.id, name: person.name }, name);
              onLeave();
            }}
          >
            <Share2 aria-hidden />
            {t("peopleGallery.exportOne", { name: person.name })}
          </Button>
        )}
      </div>

      <Reveal show={Boolean(problem)}>
        <Callout tone="error">{t("peopleGallery.removeFailed")}</Callout>
      </Reveal>
      <Reveal show={removeFailed}>
        <Callout tone="error">{t("peopleGallery.remove.failed", { name: person.name })}</Callout>
      </Reveal>
      <Reveal show={lastRemoved !== null}>
        <Callout
          tone="info"
          actions={
            <Button onClick={putBack}>
              <Undo2 aria-hidden />
              {t("peopleGallery.undo")}
            </Button>
          }
        >
          {t("peopleGallery.removed", { name: person.name })}
        </Callout>
      </Reveal>

      <Reveal show={photos.isPending}>
        <p className="flex items-center gap-2 font-semibold" role="status">
          <Spinner className="size-5" />
          {t("common.loading")}
        </p>
      </Reveal>
      <Reveal show={photos.isError}>
        <ErrorBanner error={toUserError(photos.error)} actionLabel={t("common.retry")} onAction={() => void photos.refetch()} />
      </Reveal>
      <Reveal show={Boolean(photos.data) && items.length === 0 && !hasNextPage}>
        <p className="text-muted">{t("peopleGallery.noPhotos", { name: person.name })}</p>
      </Reveal>

      <AnimatedList
        className="grid grid-cols-[repeat(auto-fill,minmax(11rem,1fr))] gap-4"
        itemClassName="space-y-2 rounded-lg border border-border bg-surface p-2 shadow-card"
        layout="tile"
        items={items}
        keyOf={(item) => item.faceId}
        renderItem={(item, index) => (
            <>
              <Thumb
                kind="photo"
                id={item.photoId}
                lazy
                alt={t("peopleGallery.photoAlt", { n: index + 1, name: person.name })}
                missingLabel={t("review.photoOffline")}
                missingText={t("review.noPicture")}
                className="aspect-[3/2] w-full rounded-md"
              />
              <Button size="default" className="w-full" onClick={() => takeOut(item.faceId)}>
                <UserX aria-hidden />
                {t("peopleGallery.notThisPerson")}
              </Button>
            </>
        )}
      />

      <Reveal show={Boolean(hasNextPage)}>
        <div ref={sentinel} className="space-y-2 text-center">
          <p className="text-muted">{t("peopleGallery.shown", { shown: items.length, total })}</p>
          <Button onClick={() => void fetchNextPage()} disabled={isFetchingNextPage}>
            {isFetchingNextPage && <Spinner className="size-5" />}
            {t("peopleGallery.showMore")}
          </Button>
        </div>
      </Reveal>

      <div className="border-t border-border pt-6">
        <RemovePersonButton name={person.name} disabled={removing} onConfirm={() => void removePerson()} />
      </div>
    </section>
  );
}
