import { useEffect, useState } from "react";

import { api, ApiError, type ProjectSummary, type RecentProject } from "./api";

// Placeholder page: proves the IPC round trip end to end. The real UI comes later.
export function App() {
  const [recent, setRecent] = useState<RecentProject[]>([]);
  const [summary, setSummary] = useState<ProjectSummary | null>(null);
  const [message, setMessage] = useState<string | null>(null);

  useEffect(() => {
    api.recentProjects().then(setRecent, (e: unknown) => setMessage(describe(e)));
  }, []);

  async function check() {
    try {
      setSummary(await api.projectSummary());
      setMessage(null);
    } catch (e) {
      setSummary(null);
      setMessage(describe(e));
    }
  }

  return (
    <main>
      <h1>Lumen Faces</h1>
      <section>
        <h2>Connection check</h2>
        <button className="primary" onClick={check}>
          Ask the app for the project summary
        </button>
        {message && <p className="error">{message}</p>}
        {summary && (
          <p>
            Project “{summary.name}”: {summary.counts.total} photos.
          </p>
        )}
      </section>
      <section>
        <h2>Recent projects</h2>
        {recent.length === 0 ? (
          <p className="muted">No recent projects yet.</p>
        ) : (
          <ul>
            {recent.map((r) => (
              <li key={r.dir}>{r.name}</li>
            ))}
          </ul>
        )}
      </section>
    </main>
  );
}

function describe(e: unknown): string {
  return e instanceof ApiError ? e.message : "Something went wrong.";
}
