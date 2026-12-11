import { Folder, Image } from "lucide-react";
import { useTranslation } from "react-i18next";

const PEOPLE = [
  { folder: "001_Ana_Perez", files: ["01.jpg", "02.jpg", "03.jpg"] },
  { folder: "002_Juan_Gomez", files: ["01.jpg", "02.jpg"] },
] as const;

const NAMING_RULES = ["naming1", "naming2", "naming3", "naming4", "naming5"] as const;

/** A tiny picture of the folder convention. Plain text on purpose: it is an example, not UI. */
export function FolderExample() {
  const { t } = useTranslation();
  return (
    <figure className="space-y-4 rounded-md border border-border bg-sunken p-4">
      <div>
        <figcaption className="mb-2 font-semibold">{t("people.exampleCaption")}</figcaption>
        <div className="font-mono text-base" aria-hidden>
          <div className="flex items-center gap-2 font-semibold">
            <Folder className="size-5 text-primary" />
            {t("people.exampleRoot")}
          </div>
          <ul className="mt-1 ml-3 space-y-2 border-l-2 border-border-strong pl-4">
            {PEOPLE.map((person) => (
              <li key={person.folder}>
                <div className="flex items-center gap-2 font-semibold">
                  <Folder className="size-5 text-primary" />
                  {person.folder}
                </div>
                <ul className="mt-1 ml-3 space-y-0.5 border-l-2 border-border-strong pl-4 text-muted">
                  {person.files.map((file) => (
                    <li key={file} className="flex items-center gap-2">
                      <Image className="size-4" />
                      {file}
                    </li>
                  ))}
                </ul>
              </li>
            ))}
          </ul>
        </div>
        <p className="mt-3 text-muted">{t("people.exampleTip")}</p>
      </div>

      <div>
        <p className="mb-1 font-semibold">{t("people.namingTitle")}</p>
        <ul className="list-disc space-y-1 pl-5 text-muted">
          {NAMING_RULES.map((rule) => (
            <li key={rule}>{t(`people.${rule}`)}</li>
          ))}
        </ul>
      </div>
    </figure>
  );
}
