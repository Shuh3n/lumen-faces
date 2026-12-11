import { ImagePlus, Replace, Trash2, UserPlus, X } from "lucide-react";
import { type FormEvent, useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { listenFileDrops, pickImages } from "../../api";
import { PhotoPreview } from "../../components/photo-preview";
import { Button } from "../../components/ui/button";
import { cn } from "../../lib/utils";
import { PhotoLightbox } from "./PhotoLightbox";

interface AddPersonFormProps {
  disabled: boolean;
  onAdd: (name: string, images: string[]) => void;
  /** Closes the form without adding anyone. */
  onCancel?: () => void;
}

const PHOTO = /\.(jpe?g|png)$/i;

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/** Adds one person: their name, and their photos dropped on the box or chosen from the computer. */
export function AddPersonForm({ disabled, onAdd, onCancel }: AddPersonFormProps) {
  const { t } = useTranslation();
  const [name, setName] = useState("");
  const [photos, setPhotos] = useState<string[]>([]);
  const [ignored, setIgnored] = useState(0);
  const [hover, setHover] = useState(false);
  const [viewing, setViewing] = useState<string | null>(null);
  const nameId = useId();
  const hintId = useId();
  const trimmed = name.trim();
  const ready = trimmed !== "" && photos.length > 0;

  function addPhotos(paths: string[]) {
    const good = paths.filter((p) => PHOTO.test(p));
    setIgnored(paths.length - good.length);
    setPhotos((current) => [...new Set([...current, ...good])]);
  }

  // Files dropped on the window land here while this form is on screen.
  useEffect(() => {
    if (disabled) return;
    let stop: (() => void) | undefined;
    let cancelled = false;
    void listenFileDrops({ onHover: setHover, onDrop: addPhotos })
      .then((unlisten) => {
        if (cancelled) unlisten();
        else stop = unlisten;
      })
      .catch(() => {
        // No drag and drop here: choosing the photos with the button still works.
      });
    return () => {
      cancelled = true;
      stop?.();
      setHover(false);
    };
  }, [disabled]);

  async function choose() {
    const chosen = await pickImages(t("people.add.pickTitle"));
    if (chosen.length > 0) addPhotos(chosen);
  }

  /** Swaps the photo being viewed for another one chosen from the computer. */
  async function replace(path: string) {
    const [other] = await pickImages(t("people.add.pickTitle"));
    if (!other || !PHOTO.test(other)) return;
    setPhotos((current) =>
      current.includes(other)
        ? current.filter((p) => p !== path)
        : current.map((p) => (p === path ? other : p)),
    );
    setViewing(null);
  }

  function submit(event: FormEvent) {
    event.preventDefault();
    if (!ready || disabled) return;
    onAdd(trimmed, photos);
    setName("");
    setPhotos([]);
    setIgnored(0);
  }

  return (
    <form
      onSubmit={submit}
      className="space-y-4 rounded-md border border-border bg-sunken p-4 sm:p-5"
    >
      <h4 className="flex items-center gap-2 text-lg font-bold">
        <UserPlus className="size-6 text-primary" aria-hidden />
        {t("people.add.title")}
      </h4>

      <div className="space-y-2">
        <label htmlFor={nameId} className="block font-bold">
          {t("people.add.nameLabel")}
        </label>
        <input
          id={nameId}
          type="text"
          value={name}
          maxLength={80}
          disabled={disabled}
          placeholder={t("people.add.namePlaceholder")}
          onChange={(event) => setName(event.target.value)}
          className="min-h-11 w-full rounded-md border-2 border-border-strong bg-surface px-3 text-base text-ink"
        />
      </div>

      <div
        className={cn(
          "space-y-3 rounded-md border-2 border-dashed p-5 text-center transition-interactive",
          hover
            ? "border-primary bg-primary-soft"
            : "border-border-strong bg-surface",
        )}
      >
        <ImagePlus className="mx-auto size-8 text-primary" aria-hidden />
        <p className="font-semibold">
          {hover ? t("people.add.dropHover") : t("people.add.dropTitle")}
        </p>
        <p className="text-muted">{t("people.add.or")}</p>
        <Button
          type="button"
          variant="secondary"
          disabled={disabled}
          onClick={() => void choose()}
        >
          <ImagePlus aria-hidden />
          {t("people.add.choose")}
        </Button>
      </div>

      <p id={hintId} className="text-muted">
        {t("people.add.rules")}
      </p>

      {ignored > 0 && (
        <p role="status" className="font-semibold text-warn-ink">
          {t("people.add.ignored", { count: ignored })}
        </p>
      )}

      {photos.length > 0 && (
        <div className="space-y-2">
          <p className="font-bold">
            {t("people.add.chosen", { count: photos.length })}
          </p>
          <ul className="flex flex-wrap gap-3">
            {photos.map((path) => (
              <li key={path} className="relative">
                <button
                  type="button"
                  onClick={() => setViewing(path)}
                  aria-label={t("people.add.open", { file: fileName(path) })}
                  title={fileName(path)}
                  className="block overflow-hidden rounded-md border-2 border-border transition-interactive hover:border-primary"
                >
                  <PhotoPreview
                    path={path}
                    size={192}
                    alt=""
                    className="size-24"
                  />
                </button>
                <button
                  type="button"
                  disabled={disabled}
                  aria-label={t("people.add.remove", { file: fileName(path) })}
                  onClick={() =>
                    setPhotos((current) => current.filter((p) => p !== path))
                  }
                  className="absolute -top-2 -right-2 grid size-8 place-content-center rounded-full border border-border-strong bg-surface text-ink shadow-card transition-interactive hover:bg-danger-soft"
                >
                  <X className="size-4" aria-hidden />
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}

      <div className="space-y-2">
        <div className="flex flex-wrap gap-3">
          <Button
            type="submit"
            variant="primary"
            size="lg"
            disabled={!ready || disabled}
            aria-describedby={hintId}
          >
            <UserPlus aria-hidden />
            {t("people.add.submit")}
          </Button>
          {onCancel && (
            <Button type="button" variant="ghost" size="lg" onClick={onCancel}>
              {t("common.cancel")}
            </Button>
          )}
        </div>
        {!ready && (
          <p className="text-muted">
            {trimmed === ""
              ? t("people.add.needName")
              : t("people.add.needPhotos")}
          </p>
        )}
      </div>
      <PhotoLightbox
        path={viewing}
        title={t("people.add.previewTitle")}
        onClose={() => setViewing(null)}
      >
        {viewing && (
          <>
            <Button
              type="button"
              variant="secondary"
              onClick={() => void replace(viewing)}
            >
              <Replace aria-hidden />
              {t("people.add.replace")}
            </Button>
            <Button
              type="button"
              variant="danger"
              onClick={() => {
                setPhotos((current) => current.filter((p) => p !== viewing));
                setViewing(null);
              }}
            >
              <Trash2 aria-hidden />
              {t("people.add.removeThis")}
            </Button>
          </>
        )}
      </PhotoLightbox>
    </form>
  );
}
