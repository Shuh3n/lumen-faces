import { Check, HelpCircle, Tag, X } from "lucide-react";
import { type FormEvent, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { UnnamedPersonDto } from "../../api";
import { ErrorBanner } from "../../components/error-banner";
import { Thumb } from "../../components/thumb";
import { Button } from "../../components/ui/button";
import { Spinner } from "../../components/ui/spinner";
import type { UserError } from "../../lib/errors";

export interface UnnamedPeopleSectionProps {
  /** People Lumen noticed in several photos who are not on the list, biggest first. */
  people: UnnamedPersonDto[];
  /** Photos holding a face Lumen could not place with anyone. */
  unidentifiedPhotos: number;
  /** Naming is not possible now: another job holds the single job slot. */
  disabled: boolean;
  /** The person whose name is being saved right now. */
  savingKey: number | null;
  error: UserError | null;
  onName: (key: number, name: string) => void;
  onDismissError: () => void;
}

/**
 * After the people on the list: the people nobody enrolled ("Person A") with a face to
 * recognise them by and a way to give each a name, and how many photos are still unidentified.
 */
export function UnnamedPeopleSection({
  people,
  unidentifiedPhotos,
  disabled,
  savingKey,
  error,
  onName,
  onDismissError,
}: UnnamedPeopleSectionProps) {
  const { t } = useTranslation();
  // One name is typed at a time. It stays open (and typed) when saving fails.
  const [editing, setEditing] = useState<number | null>(null);

  if (people.length === 0 && unidentifiedPhotos === 0) return null;

  return (
    <section aria-labelledby="unnamed-heading" className="space-y-4">
      <div className="space-y-1">
        <h3 id="unnamed-heading" className="text-lg font-bold">
          {t("results.unnamed.heading")}
        </h3>
        {people.length > 0 && <p>{t("results.unnamed.explain")}</p>}
      </div>

      {error && <ErrorBanner error={error} onDismiss={onDismissError} />}

      {people.length > 0 && (
        <ul aria-label={t("results.unnamed.listLabel")} className="grid gap-3 sm:grid-cols-2">
          {people.map((person) => {
            const label = t("results.unnamed.person", { letter: person.letter });
            return (
              <li key={person.key} className="space-y-3 rounded-lg border-2 border-border bg-surface p-3 shadow-card">
                <div className="flex items-center gap-4">
                  <Thumb
                    kind="face"
                    id={person.representativeFaceId}
                    alt=""
                    missingLabel={t("results.unnamed.faceAlt", { label })}
                    className="size-20 shrink-0 rounded-full border-2 border-border"
                  />
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-lg font-bold">{label}</p>
                    <p className="text-muted">{t("results.unnamed.photoCount", { count: person.photoCount })}</p>
                  </div>
                </div>
                {editing === person.key ? (
                  <NameForm
                    label={label}
                    saving={savingKey === person.key}
                    disabled={disabled}
                    onCancel={() => setEditing(null)}
                    onSave={(name) => onName(person.key, name)}
                  />
                ) : (
                  <Button
                    disabled={disabled}
                    aria-label={t("results.unnamed.giveNameTo", { label })}
                    onClick={() => setEditing(person.key)}
                  >
                    <Tag aria-hidden />
                    {t("results.unnamed.giveName")}
                  </Button>
                )}
              </li>
            );
          })}
        </ul>
      )}

      {unidentifiedPhotos > 0 && (
        <div className="space-y-1 rounded-md bg-sunken p-4">
          <p className="flex items-center gap-2 font-semibold [&_svg]:size-6">
            <HelpCircle aria-hidden />
            {t("results.unnamed.unidentified", { count: unidentifiedPhotos })}
          </p>
          <p className="text-muted">{t("results.unnamed.unidentifiedHelp")}</p>
        </div>
      )}
    </section>
  );
}

function NameForm({
  label,
  saving,
  disabled,
  onCancel,
  onSave,
}: {
  label: string;
  saving: boolean;
  disabled: boolean;
  onCancel: () => void;
  onSave: (name: string) => void;
}) {
  const { t } = useTranslation();
  const [name, setName] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const inputId = useId();
  const trimmed = name.trim();

  useEffect(() => {
    input.current?.focus();
  }, []);

  function submit(event: FormEvent) {
    event.preventDefault();
    if (trimmed !== "" && !saving && !disabled) onSave(trimmed);
  }

  return (
    <form onSubmit={submit} className="space-y-2">
      <label className="block font-bold" htmlFor={inputId}>
        {t("results.unnamed.nameLabel", { label })}
      </label>
      <input
        id={inputId}
        ref={input}
        type="text"
        value={name}
        maxLength={80}
        disabled={saving}
        onChange={(event) => setName(event.target.value)}
        className="min-h-11 w-full rounded-md border-2 border-border-strong bg-surface px-3 text-base text-ink"
      />
      <div className="flex flex-wrap gap-2">
        <Button type="submit" variant="primary" disabled={trimmed === "" || saving || disabled}>
          <Check aria-hidden />
          {t("results.unnamed.save")}
        </Button>
        <Button variant="ghost" onClick={onCancel} disabled={saving}>
          <X aria-hidden />
          {t("common.cancel")}
        </Button>
      </div>
      {saving && (
        <p className="flex items-center gap-2 font-semibold" role="status">
          <Spinner className="size-5" />
          {t("results.unnamed.saving")}
        </p>
      )}
    </form>
  );
}
