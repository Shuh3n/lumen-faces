import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { ChevronDown, ImagePlus, Replace, Trash2, UserRound, Users } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { api, pickImages } from "../../api";
import { PhotoPreview } from "../../components/photo-preview";
import { Button } from "../../components/ui/button";
import * as CollapsiblePrimitive from "@radix-ui/react-collapsible";

import { Collapsible, CollapsibleContent } from "../../components/ui/collapsible";
import { RemovePersonButton } from "../people-gallery/RemovePersonButton";
import { PhotoLightbox } from "./PhotoLightbox";

const PHOTO = /\.(jpe?g|png)$/i;

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

interface PeopleListProps {
  /** Changes whenever people or their photos may have changed, so the list reloads. */
  version: number | string;
  /** Another job is running: photos cannot be changed right now. */
  disabled?: boolean;
  /** Adds and/or removes photos of one person. Without it the list is read-only. */
  onUpdate?: (name: string, add: string[], remove: string[]) => void;
  /** Forgets a person with their photos (asks first). */
  onRemove?: (id: number, name: string) => void;
  /** Names of the people whose photos are shown, kept by the parent so they stay open. */
  open?: string[];
  onOpenChange?: (name: string, open: boolean) => void;
}

/** The people already added: a profile picture, the name, and their photos one click away. */
export function PeopleList({ version, disabled = false, onUpdate, onRemove, open, onOpenChange }: PeopleListProps) {
  const { t } = useTranslation();
  const [ownOpen, setOwnOpen] = useState<string[]>([]);
  const openNames = open ?? ownOpen;
  function toggle(name: string, isOpen: boolean) {
    if (onOpenChange) onOpenChange(name, isOpen);
    else setOwnOpen((cur) => (isOpen ? [...cur, name] : cur.filter((n) => n !== name)));
  }
  const [viewing, setViewing] = useState<{ name: string; path: string } | null>(null);
  const people = useQuery({
    queryKey: ["people-photos", version],
    queryFn: api.peoplePhotos,
    // Keep showing the old list while the new one loads, so open rows stay open.
    placeholderData: keepPreviousData,
    retry: false,
  });
  const list = people.data ?? [];
  if (list.length === 0) return null;
  const viewed = viewing ? list.find((p) => p.name === viewing.name) : undefined;
  const onlyOne = (viewed?.photos.length ?? 0) <= 1;

  async function addMore(name: string) {
    const chosen = (await pickImages(t("people.add.pickTitle"))).filter((p) => PHOTO.test(p));
    if (chosen.length > 0) onUpdate?.(name, chosen, []);
  }

  async function replace(name: string, path: string) {
    const [other] = (await pickImages(t("people.add.pickTitle"))).filter((p) => PHOTO.test(p));
    if (!other) return;
    onUpdate?.(name, [other], [path]);
    setViewing(null);
  }

  return (
    <section className="animate-fade space-y-3" aria-labelledby="people-list-title">
      <h3 id="people-list-title" className="flex items-center gap-2 text-lg font-bold">
        <Users className="size-6 text-primary" aria-hidden />
        {t("people.list.title", { count: list.length })}
      </h3>
      <ul className="divide-y divide-border overflow-hidden rounded-md border border-border">
        {list.map((person) => (
          <li key={person.name}>
            <Collapsible open={openNames.includes(person.name)} onOpenChange={(isOpen) => toggle(person.name, isOpen)}>
              <CollapsiblePrimitive.Trigger className="group flex min-h-16 w-full items-center gap-3 px-4 py-3 text-left transition-interactive hover:bg-sunken data-[state=open]:bg-sunken">
                <Avatar path={person.photos[0]} />
                <span className="min-w-0 flex-1">
                  <span className="block truncate font-semibold">{person.name}</span>
                  <span className="block text-muted">{t("people.list.photos", { count: person.photos.length })}</span>
                </span>
                <span className="inline-flex items-center gap-1 text-muted">
                  {t("people.list.see")}
                  <ChevronDown className="size-4 transition-transform group-data-[state=open]:rotate-180" aria-hidden />
                </span>
              </CollapsiblePrimitive.Trigger>
              <CollapsibleContent>
                <div className="space-y-3 px-4 pt-1 pb-4">
                  <ul className="flex flex-wrap gap-3">
                    {person.photos.map((path) => (
                      <li key={path}>
                        <button
                          type="button"
                          onClick={() => setViewing({ name: person.name, path })}
                          aria-label={t("people.list.open", { file: fileName(path) })}
                          title={fileName(path)}
                          className="block overflow-hidden rounded-md border-2 border-border transition-interactive hover:border-primary"
                        >
                          <PhotoPreview path={path} size={192} alt="" className="size-24" />
                        </button>
                      </li>
                    ))}
                  </ul>
                  <div className="flex flex-wrap items-center justify-between gap-3">
                    {onUpdate && (
                      <Button variant="secondary" disabled={disabled} onClick={() => void addMore(person.name)}>
                        <ImagePlus aria-hidden />
                        {t("people.list.addMore")}
                      </Button>
                    )}
                    {onRemove && person.id !== null && (
                      <RemovePersonButton
                        subtle
                        name={person.name}
                        disabled={disabled}
                        onConfirm={() => onRemove(person.id as number, person.name)}
                      />
                    )}
                  </div>
                </div>
              </CollapsibleContent>
            </Collapsible>
          </li>
        ))}
      </ul>
      <PhotoLightbox path={viewing?.path ?? null} title={viewing?.name ?? ""} onClose={() => setViewing(null)}>
        {viewing && onUpdate && (
          <>
            <Button variant="secondary" disabled={disabled} onClick={() => void replace(viewing.name, viewing.path)}>
              <Replace aria-hidden />
              {t("people.add.replace")}
            </Button>
            <Button
              variant="danger"
              disabled={disabled || onlyOne}
              onClick={() => {
                onUpdate(viewing.name, [], [viewing.path]);
                setViewing(null);
              }}
            >
              <Trash2 aria-hidden />
              {t("people.add.removeThis")}
            </Button>
            {onlyOne && <p className="basis-full text-center text-muted">{t("people.list.keepOne")}</p>}
          </>
        )}
      </PhotoLightbox>
    </section>
  );
}

function Avatar({ path }: { path?: string }) {
  if (!path) {
    return (
      <span className="grid size-14 shrink-0 place-content-center rounded-full bg-sunken text-muted" aria-hidden>
        <UserRound className="size-7" />
      </span>
    );
  }
  return <PhotoPreview path={path} size={160} alt="" className="size-14 shrink-0 rounded-full border border-border" />;
}
