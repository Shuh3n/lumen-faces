import { Check, HelpCircle, Tag, X } from "lucide-react";
import { type FormEvent, type Ref, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { UnnamedPersonDto } from "../../api";
import { ErrorBanner } from "../../components/error-banner";
import { AnimatedList, Reveal } from "../../components/motion";
import { Thumb } from "../../components/thumb";
import { Button } from "../../components/ui/button";
import { Callout } from "../../components/ui/callout";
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
  /** The list is still being worked out (nothing to show yet). */
  loading?: boolean;
  /** The list could not be worked out. */
  loadFailed?: boolean;
  onRetryLoad?: () => void;
  /** A name form was opened. */
  onStartNaming?: () => void;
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
  loading = false,
  loadFailed = false,
  onRetryLoad,
  onStartNaming,
}: UnnamedPeopleSectionProps) {
  const { t } = useTranslation();
  // One name is typed at a time. It stays open (and typed) when saving fails.
  const [editing, setEditing] = useState<number | null>(null);
  const openers = useRef(new Map<number, HTMLButtonElement>());

  // A saved name closes its form; a failed save leaves it open with what was typed.
  const wasSaving = useRef<number | null>(null);
  useEffect(() => {
    const finished = wasSaving.current;
    wasSaving.current = savingKey;
    if (finished !== null && savingKey === null && error === null) {
      setEditing((open) => (open === finished ? null : open));
    }
  }, [savingKey, error]);
  // The person being named may disappear (the list refreshed): never keep a form for nobody.
  useEffect(() => {
    setEditing((open) => (open !== null && !people.some((p) => p.key === open) ? null : open));
  }, [people]);

  const empty = people.length === 0 && unidentifiedPhotos === 0;
  if (empty && !loading && !loadFailed) return null;

  return (
    <section aria-labelledby="unnamed-heading" className="space-y-4">
      <div className="space-y-1">
        <h3 id="unnamed-heading" className="text-lg font-bold">
          {people.length === 0 && !loading && !loadFailed ? t("results.unnamed.headingUnidentified") : t("results.unnamed.heading")}
        </h3>
        <Reveal show={people.length > 0}>
          <p>{t("results.unnamed.explain")}</p>
        </Reveal>
      </div>

      <Reveal show={loading && empty}>
        <p className="flex items-center gap-2 font-semibold" role="status">
          <Spinner className="size-5" />
          {t("results.unnamed.loading")}
        </p>
      </Reveal>

      <Reveal show={loadFailed && empty}>
        <ErrorBanner
          error={{ code: "unnamed_people", message: t("results.unnamed.loadError") }}
          actionLabel={onRetryLoad ? t("common.retry") : undefined}
          onAction={onRetryLoad}
        />
      </Reveal>

      <Reveal show={Boolean(error)}>{error && <ErrorBanner error={error} onDismiss={onDismissError} />}</Reveal>

      <AnimatedList
        aria-label={t("results.unnamed.listLabel")}
        className="grid gap-3 sm:grid-cols-2"
        itemClassName="space-y-3 rounded-lg border-2 border-border bg-surface p-3 shadow-card"
        layout="tile"
        items={people}
        keyOf={(person) => person.key}
        renderItem={(person) => {
            const label = t("results.unnamed.person", { letter: person.letter });
            return (
              <>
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
                <Reveal show={editing === person.key}>
                  <NameForm
                    label={label}
                    saving={savingKey === person.key}
                    disabled={disabled}
                    onCancel={() => {
                      setEditing(null);
                      requestAnimationFrame(() => openers.current.get(person.key)?.focus());
                    }}
                    onSave={(name) => onName(person.key, name)}
                  />
                </Reveal>
                <Reveal show={editing !== person.key}>
                  <Button
                    ref={(node) => {
                      if (node) openers.current.set(person.key, node);
                    }}
                    disabled={disabled}
                    aria-label={t("results.unnamed.giveNameTo", { label })}
                    onClick={() => {
                      setEditing(person.key);
                      onStartNaming?.();
                    }}
                  >
                    <Tag aria-hidden />
                    {t("results.unnamed.giveName")}
                  </Button>
                </Reveal>
              </>
            );
          }}
      />

      <Reveal show={unidentifiedPhotos > 0}>
        <div className="space-y-1 rounded-md bg-sunken p-4">
          <p className="flex items-center gap-2 font-semibold [&_svg]:size-6">
            <HelpCircle aria-hidden />
            {t("results.unnamed.unidentified", { count: unidentifiedPhotos })}
          </p>
          <p className="text-muted">{t("results.unnamed.unidentifiedHelp")}</p>
        </div>
      </Reveal>
    </section>
  );
}

/**
 * Says who was just added. The polite live region is always in the page (empty until there is a
 * message) so screen readers announce the text when it appears; the page also moves focus here,
 * because the form that was used is gone.
 */
export function NamedConfirmation({
  confirmation,
  ref,
}: {
  confirmation: { name: string; photoCount: number } | null;
  ref?: Ref<HTMLDivElement>;
}) {
  const { t } = useTranslation();
  return (
    <div ref={ref} role="status" tabIndex={-1} className="rounded-md outline-offset-2">
      {/* The wrapper is the live region; a second one inside would be read twice. */}
      <Reveal show={Boolean(confirmation)}>
        {confirmation && (
          <Callout tone="success" role={undefined} title={t("results.unnamed.added", { name: confirmation.name, count: confirmation.photoCount })}>
            {t("results.unnamed.addedHelp")}
          </Callout>
        )}
      </Reveal>
    </div>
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
  const helpId = useId();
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
        placeholder={t("results.unnamed.namePlaceholder")}
        aria-describedby={helpId}
        disabled={saving}
        onChange={(event) => setName(event.target.value)}
        className="min-h-11 w-full rounded-md border-2 border-border-strong bg-surface px-3 text-base text-ink"
      />
      <p id={helpId} className="text-muted">
        {t("results.unnamed.nameHelp")}
      </p>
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
