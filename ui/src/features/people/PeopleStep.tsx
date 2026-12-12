import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { api, pickFolder } from "../../api";
import { toUserError, type UserError } from "../../lib/errors";
import { isBusy, useJobStore } from "../../state/job-store";
import { refreshSummary } from "../../state/queries";
import { PeopleStepView } from "./PeopleStepView";

export function PeopleStep({ peopleCount, onNext }: { peopleCount: number; onNext: () => void }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const job = useJobStore();
  const [commandError, setCommandError] = useState<UserError | null>(null);

  const enrolling = job.activeJob === "enroll";
  const jobError = job.error?.job === "enroll" ? job.error.error : null;

  async function choose() {
    const folder = await pickFolder(t("people.pickTitle"));
    if (!folder) return;
    setCommandError(null);
    job.dispatch({ type: "job-started", job: "enroll" });
    try {
      await api.enrollFolder(folder);
    } catch (error) {
      job.dispatch({ type: "job-ended", job: "enroll" });
      setCommandError(toUserError(error));
      void refreshSummary(client);
    }
  }

  async function addPerson(name: string, images: string[]) {
    setCommandError(null);
    job.dispatch({ type: "job-started", job: "enroll" });
    try {
      await api.addPerson(name, images);
    } catch (error) {
      job.dispatch({ type: "job-ended", job: "enroll" });
      setCommandError(toUserError(error));
      void refreshSummary(client);
    }
  }

  async function updatePhotos(name: string, add: string[], remove: string[]) {
    setCommandError(null);
    if (add.length > 0) job.dispatch({ type: "job-started", job: "enroll" });
    try {
      await api.updatePersonPhotos(name, add, remove);
      void client.invalidateQueries({ queryKey: ["people-photos"] });
    } catch (error) {
      if (add.length > 0) job.dispatch({ type: "job-ended", job: "enroll" });
      setCommandError(toUserError(error));
      void refreshSummary(client);
    }
  }

  async function removePerson(id: number) {
    setCommandError(null);
    try {
      await api.deletePerson(id);
    } catch (error) {
      setCommandError(toUserError(error));
    } finally {
      void client.invalidateQueries({ queryKey: ["people-photos"] });
      void refreshSummary(client);
    }
  }

  return (
    <PeopleStepView
      peopleCount={peopleCount}
      busy={isBusy(job) && !enrolling}
      busyJob={job.activeJob ?? (job.runState !== "idle" ? "process" : null)}
      enrolling={enrolling}
      progress={job.enroll}
      results={job.enrollResult}
      error={commandError ?? jobError}
      onChoose={() => void choose()}
      onAddPerson={(name, images) => void addPerson(name, images)}
      onUpdatePhotos={(name, add, remove) => void updatePhotos(name, add, remove)}
      onRemovePerson={(id) => void removePerson(id)}
      onNext={onNext}
      onDismissError={() => {
        setCommandError(null);
        job.dispatch({ type: "dismiss-error" });
      }}
    />
  );
}
