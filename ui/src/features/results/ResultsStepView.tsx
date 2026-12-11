import { ArrowRight, CheckCircle2, HelpCircle, RefreshCw, SearchCheck, Users } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { JobKind } from "../../api";
import { BusyNote } from "../../components/busy-note";
import { ErrorBanner } from "../../components/error-banner";
import { HelpToggle } from "../../components/help-toggle";
import { Reveal } from "../../components/motion";
import { Button } from "../../components/ui/button";
import { Spinner } from "../../components/ui/spinner";
import type { UserError } from "../../lib/errors";
import { cn } from "../../lib/utils";

export interface ResultsStepViewProps {
  /** Faces per group, or null before anything was sorted. */
  results: { auto: number; review: number; unknown: number } | null;
  photosReady: boolean;
  peopleCount: number;
  matching: boolean;
  /** Another job holds the single job slot. */
  busy: boolean;
  busyJob?: JobKind | null;
  error: UserError | null;
  onUpdate: () => void;
  onDismissError: () => void;
  /** Opens the full-screen review of the faces Lumen is not sure about. */
  onReview: () => void;
  /** Opens the people gallery. */
  onOpenPeople: () => void;
  /** Opens step 4 (share). */
  onNext: () => void;
  /** The people nobody enrolled, shown after the people on the list. */
  unnamed?: ReactNode;
}

export function ResultsStepView({
  results,
  photosReady,
  peopleCount,
  matching,
  busy,
  busyJob,
  error,
  onUpdate,
  onDismissError,
  onReview,
  onOpenPeople,
  onNext,
  unnamed,
}: ResultsStepViewProps) {
  const { t } = useTranslation();
  const canUpdate = photosReady && peopleCount > 0;

  return (
    <div className="space-y-6">
      <div className="space-y-2">
        <h3 className="text-lg font-bold">{t("results.heading")}</h3>
        <p>{t("results.explain")}</p>
      </div>

      <Reveal show={Boolean(error)}>
        {error && (
          <ErrorBanner
            error={error}
            actionLabel={error.code === "busy" ? undefined : t("common.retry")}
            onAction={onUpdate}
            onDismiss={onDismissError}
          />
        )}
      </Reveal>

      <Reveal show={matching}>
        <p className="flex items-center gap-2 font-semibold" role="status">
          <Spinner className="size-5" />
          {t("results.matching")}
        </p>
      </Reveal>

      {results ? (
        <dl className="animate-fade grid gap-3 sm:grid-cols-3">
          <Stat
            tone="success"
            icon={<CheckCircle2 aria-hidden />}
            label={t("results.auto")}
            value={results.auto}
          />
          <Stat
            tone="warn"
            icon={<SearchCheck aria-hidden />}
            label={t("results.review")}
            value={results.review}
          />
          <Stat
            tone="neutral"
            icon={<HelpCircle aria-hidden />}
            label={t("results.unknown")}
            value={results.unknown}
          />
        </dl>
      ) : (
        !matching && (
          <p className="text-muted">{peopleCount === 0 ? t("results.needPeople") : t("results.waiting")}</p>
        )
      )}

      <Reveal show={Boolean(results)}>
        <HelpToggle label={t("results.meaning")}>
          <dl className="space-y-2">
            {(["auto", "review", "unknown"] as const).map((key) => (
              <div key={key}>
                <dt className="font-semibold">{t(`results.${key}`)}</dt>
                <dd className="text-muted">{t(`results.${key}Help`)}</dd>
              </div>
            ))}
          </dl>
        </HelpToggle>
      </Reveal>

      <Reveal show={Boolean(results) && peopleCount > 0}>
        <div className="animate-fade space-y-2">
          {results && results.review > 0 ? (
            <>
              <Button variant="primary" size="lg" onClick={onReview} disabled={matching}>
                <SearchCheck aria-hidden />
                {t("results.reviewCta", { count: results.review })}
              </Button>
              <p className="text-muted">{t("results.reviewCtaHint")}</p>
              <div>
                <Button onClick={onOpenPeople} disabled={matching}>
                  <Users aria-hidden />
                  {t("results.viewPeople")}
                </Button>
              </div>
            </>
          ) : (
            <>
              <p className="font-semibold text-success-ink">{t("results.allChecked")}</p>
              <Button variant="primary" size="lg" onClick={onOpenPeople} disabled={matching}>
                <Users aria-hidden />
                {t("results.viewPeople")}
              </Button>
              <p className="text-muted">{t("results.viewPeopleHint")}</p>
            </>
          )}
        </div>
      </Reveal>

      {results && unnamed}

      {/* Sharing what is ready never has to wait for the doubtful faces: it is the main button
          once everything is checked, and a quieter way forward before that. */}
      <Reveal show={Boolean(results) && peopleCount > 0}>
        <Button
          size="lg"
          variant={results && results.review === 0 ? "primary" : "secondary"}
          onClick={onNext}
          disabled={matching}
          className="w-full sm:w-auto"
        >
          {t("steps.next.share")}
          <ArrowRight aria-hidden />
        </Button>
      </Reveal>

      {/* Matching runs by itself after every search; this is only for after changing people. */}
      <HelpToggle label={t("results.moreOptions")}>
        <Button variant="secondary" onClick={onUpdate} disabled={!canUpdate || matching || busy}>
          <RefreshCw aria-hidden />
          {t("results.update")}
        </Button>
        <p className="text-muted">{t("results.updateHelp")}</p>
        <Reveal show={busy}>
          <BusyNote job={busyJob} />
        </Reveal>
      </HelpToggle>
    </div>
  );
}

const statTone = {
  success: "bg-success-soft text-success-ink",
  warn: "bg-warn-soft text-warn-ink",
  neutral: "bg-sunken text-ink",
} as const;

function Stat({
  tone,
  icon,
  label,
  value,
}: {
  tone: keyof typeof statTone;
  icon: ReactNode;
  label: string;
  value: number;
}) {
  const { t, i18n } = useTranslation();
  return (
    <div className={cn("rounded-md p-4 [&_svg]:size-6", statTone[tone])}>
      <dt className="flex items-center gap-2 font-semibold">
        {icon}
        {label}
      </dt>
      <dd className="mt-1">
        <span className="block text-3xl font-bold tabular-nums">
          {value.toLocaleString(i18n.language)} <span className="text-base font-semibold">{t("results.unit", { count: value })}</span>
        </span>
      </dd>
    </div>
  );
}
