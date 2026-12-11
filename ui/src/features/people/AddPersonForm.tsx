import { ImagePlus, UserPlus, X } from "lucide-react";
import { type FormEvent, useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { listenFileDrops, pickImages } from "../../api";
import { Button } from "../../components/ui/button";
import { cn } from "../../lib/utils";

interface AddPersonFormProps {
  disabled: boolean;
  onAdd: (name: string, images: string[]) => void;
}

const PHOTO = /\.(jpe?g|png)$/i;

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/** Adds one person: their name, and their photos dropped on the box or chosen from the computer. */
export function AddPersonForm({ disabled, onAdd }: AddPersonFormProps) {
  const { t } = useTranslation();
  const [name, setName] = useState("");
  const [photos, setPhotos] = useState<string[]>([]);
  const [ignored, setIgnored] = useState(0);
  const [hover, setHover] = useState(false);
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

  function submit(event: FormEvent) {
    event.preventDefault();
    if (!ready || disabled) return;
    onAdd(trimmed, photos);
    setName("");
    setPhotos([]);
    setIgnored(0);
  }

  return (
    <form onSubmit={submit} className="space-y-4 rounded-md border border-border bg-sunken p-4 sm:p-5">
      <h4 className="text-lg font-bold">{t("people.add.title")}</h4>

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
          hover ? "border-primary bg-primary-soft" : "border-border-strong bg-surface",
        )}
      >
        <ImagePlus className="mx-auto size-8 text-primary" aria-hidden />
        <p className="font-semibold">{hover ? t("people.add.dropHover") : t("people.add.dropTitle")}</p>
        <p className="text-muted">{t("people.add.or")}</p>
        <Button type="button" variant="secondary" disabled={disabled} onClick={() => void choose()}>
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
          <p className="font-bold">{t("people.add.chosen", { count: photos.length })}</p>
          <ul className="flex flex-wrap gap-2">
            {photos.map((path) => (
              <li
                key={path}
                className="inline-flex min-h-11 max-w-full items-center gap-2 rounded-md border border-border bg-surface pl-3"
              >
                <span className="truncate font-mono text-base" title={path}>
                  {fileName(path)}
                </span>
                <button
                  type="button"
                  disabled={disabled}
                  aria-label={t("people.add.remove", { file: fileName(path) })}
                  onClick={() => setPhotos((current) => current.filter((p) => p !== path))}
                  className="grid min-h-11 min-w-11 place-content-center rounded-md text-muted transition-interactive hover:bg-primary-soft hover:text-on-primary-soft"
                >
                  <X className="size-5" aria-hidden />
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}

      <div className="space-y-2">
        <Button type="submit" variant="primary" size="lg" disabled={!ready || disabled} aria-describedby={hintId}>
          <UserPlus aria-hidden />
          {t("people.add.submit")}
        </Button>
        {!ready && (
          <p className="text-muted">{trimmed === "" ? t("people.add.needName") : t("people.add.needPhotos")}</p>
        )}
      </div>
    </form>
  );
}
