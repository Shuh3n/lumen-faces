import { useQuery } from "@tanstack/react-query";
import { ChevronDown, UserRound } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { api } from "../../api";
import { PhotoPreview } from "../../components/photo-preview";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "../../components/ui/collapsible";
import { PhotoLightbox } from "./PhotoLightbox";

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

interface PeopleListProps {
  /** Changes whenever someone is added, so the list reloads. */
  version: number;
}

/** The people already added: a profile picture, the name, and their photos one click away. */
export function PeopleList({ version }: PeopleListProps) {
  const { t } = useTranslation();
  const [viewing, setViewing] = useState<{ name: string; path: string } | null>(
    null,
  );
  const people = useQuery({
    queryKey: ["people-photos", version],
    queryFn: api.peoplePhotos,
    retry: false,
  });
  const list = people.data ?? [];
  if (list.length === 0) return null;

  return (
    <section
      className="animate-fade space-y-3"
      aria-labelledby="people-list-title"
    >
      <h3 id="people-list-title" className="text-lg font-bold">
        {t("people.list.title", { count: list.length })}
      </h3>
      <ul className="divide-y divide-border rounded-md border border-border">
        {list.map((person) => (
          <li key={person.name}>
            <Collapsible>
              <CollapsibleTrigger className="group flex w-full items-center gap-3 px-4 py-3 text-left">
                <Avatar path={person.photos[0]} />
                <span className="min-w-0 flex-1">
                  <span className="block truncate font-semibold">
                    {person.name}
                  </span>
                  <span className="block text-muted">
                    {t("people.list.photos", { count: person.photos.length })}
                  </span>
                </span>
                <span className="inline-flex items-center gap-1 text-muted">
                  {t("people.list.see")}
                  <ChevronDown
                    className="size-4 transition-transform group-data-[state=open]:rotate-180"
                    aria-hidden
                  />
                </span>
              </CollapsibleTrigger>
              <CollapsibleContent>
                <ul className="flex flex-wrap gap-3 px-4 pt-1 pb-4">
                  {person.photos.map((path) => (
                    <li key={path}>
                      <button
                        type="button"
                        onClick={() => setViewing({ name: person.name, path })}
                        aria-label={t("people.list.open", {
                          file: fileName(path),
                        })}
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
                    </li>
                  ))}
                </ul>
              </CollapsibleContent>
            </Collapsible>
          </li>
        ))}
      </ul>
      <PhotoLightbox
        path={viewing?.path ?? null}
        title={viewing?.name ?? ""}
        onClose={() => setViewing(null)}
      />
    </section>
  );
}

function Avatar({ path }: { path?: string }) {
  if (!path) {
    return (
      <span
        className="grid size-14 shrink-0 place-content-center rounded-full bg-sunken text-muted"
        aria-hidden
      >
        <UserRound className="size-7" />
      </span>
    );
  }
  return (
    <PhotoPreview
      path={path}
      size={160}
      alt=""
      className="size-14 shrink-0 rounded-full border border-border"
    />
  );
}
