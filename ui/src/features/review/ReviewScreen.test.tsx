import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ApiError, type Backend, installBackend } from "../../api";
import { createMockReview, type MockReview } from "../../mock/review";
import { ReviewScreen } from "./ReviewScreen";

let mock: MockReview;
let decisions = { auto: 0, review: 0, unknown: 0, manual: 0, rejected: 0 };
let calls: string[] = [];

/** The dev mock's review data behind the real api surface, with every call recorded. */
function install(review: number, people = 6) {
  decisions = { auto: 0, review, unknown: 0, manual: 0, rejected: 0 };
  calls = [];
  mock = createMockReview({ decisions: () => decisions, setDecisions: (next) => (decisions = next) });
  mock.reset({ people, review });
  const api = { ...mock.api };
  const decideFace = api.decideFace;
  const undoDecisions = api.undoDecisions;
  api.decideFace = (faceId, decision) => {
    calls.push(`decide:${faceId}:${decision.kind}${decision.kind === "confirm" ? `:${decision.personId}` : ""}`);
    return decideFace(faceId, decision);
  };
  api.undoDecisions = (n) => {
    calls.push(`undo:${n}`);
    return undoDecisions(n);
  };
  installBackend({ api, thumbUrl: mock.thumbUrl } as unknown as Backend);
}

function renderReview(props: Partial<Parameters<typeof ReviewScreen>[0]> = {}) {
  const onLeave = vi.fn();
  const onSeePeople = vi.fn();
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <ReviewScreen onLeave={onLeave} onSeePeople={onSeePeople} {...props} />
    </QueryClientProvider>,
  );
  return { onLeave, onSeePeople, client };
}

const question = () => screen.findByRole("heading", { level: 1 });

/**
 * Focus is moved by a passive effect (useEffect), which React runs after the commit, not with it.
 * `findBy*` resolves as soon as the DOM mutates, which on a slow machine can be before that effect
 * ran, so asserting focus right after it is a race. Wait for the focus itself instead.
 */
const expectFocus = (element: HTMLElement) => waitFor(() => expect(element).toHaveFocus());

beforeEach(() => install(5));
// Unmount first: a late render (prefetched next face) must not run after the backend is gone,
// where thumbUrl falls back to the real Tauri API (the old intermittent "convertFileSrc" failure).
afterEach(() => {
  cleanup();
  installBackend(null);
});

describe("ReviewScreen, keyboard only", () => {
  it("asks about the first face with its suggested person and the picture to compare", async () => {
    renderReview();
    expect(await question()).toHaveTextContent("Is this Ana Pérez?");
    expect(screen.getByText("1 of 5")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Yes, it's Ana/ })).toBeInTheDocument();
    // The face, its reference, and the photo it comes from.
    expect(screen.getByAltText("The face to check")).toBeInTheDocument();
    expect(screen.getByAltText("A face of Ana Pérez, to compare")).toBeInTheDocument();
    expect(screen.getByAltText("The photo where this face appears")).toBeInTheDocument();
    // Visible keyboard hints, and the first button is ready to use.
    expect(screen.getByRole("list", { name: "Keyboard" })).toBeInTheDocument();
    await expectFocus(screen.getByRole("button", { name: /Yes, it's Ana/ }));
  });

  it("announces the current question to screen readers", async () => {
    renderReview();
    await question();
    expect(screen.getByRole("status")).toHaveTextContent("Face 1 of 5. Is this Ana Pérez?");
  });

  it("Y confirms the suggestion and moves to the next face", async () => {
    const user = userEvent.setup();
    renderReview();
    await question();
    await user.keyboard("y");
    expect(await screen.findByText("2 of 5")).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Is this Juan Gómez?");
    await waitFor(() => expect(calls).toEqual(["decide:1:confirm:1"]));
  });

  it("Enter confirms once, not twice, while the first button has focus", async () => {
    const user = userEvent.setup();
    renderReview();
    await question();
    await user.keyboard("{Enter}");
    expect(await screen.findByText("2 of 5")).toBeInTheDocument();
    await waitFor(() => expect(calls).toHaveLength(1));
  });

  it("N then a number picks another person; N again says 'not on the list'", async () => {
    const user = userEvent.setup();
    renderReview();
    await question();
    await user.keyboard("s"); // face 2 has two suggestions; skip face 1 first
    // Face 2 (Juan, then Lucía): "not them" opens the choice.
    await user.keyboard("n");
    expect(await screen.findByRole("heading", { level: 1, name: "Then who is it?" })).toBeInTheDocument();
    await expectFocus(screen.getByRole("button", { name: /It's Lucía Díaz/ }));
    expect(screen.getByRole("status")).toHaveTextContent("Then who is it?");
    await user.keyboard("1");
    await waitFor(() => expect(calls).toContain("decide:2:confirm:3"));

    // Face 3 has three suggestions: N, N is "not on the list".
    await user.keyboard("n");
    await screen.findByRole("heading", { level: 1, name: "Then who is it?" });
    await user.keyboard("n");
    await waitFor(() => expect(calls).toContain("decide:3:reject"));
  });

  it("with nobody else suggested, N alone says 'not on the list'", async () => {
    const user = userEvent.setup();
    renderReview();
    await question();
    await user.keyboard("n"); // face 1 has a single suggestion
    await waitFor(() => expect(calls).toEqual(["decide:1:reject"]));
    expect(screen.queryByRole("heading", { name: "Then who is it?" })).not.toBeInTheDocument();
  });

  it("Escape goes back from the choice without answering", async () => {
    const user = userEvent.setup();
    const { onLeave } = renderReview();
    await question();
    await user.keyboard("s");
    await user.keyboard("n");
    await screen.findByRole("heading", { name: "Then who is it?" });
    await user.keyboard("{Escape}");
    expect(await screen.findByRole("heading", { level: 1 })).toHaveTextContent("Is this Juan Gómez?");
    expect(onLeave).not.toHaveBeenCalled();
    expect(calls).toEqual(["decide:1:skip"]);
  });

  it("S skips to the end; U undoes and returns to the same face", async () => {
    const user = userEvent.setup();
    renderReview();
    await question();
    await user.keyboard("s");
    expect(await screen.findByRole("heading", { level: 1 })).toHaveTextContent("Is this Juan Gómez?");
    expect(screen.getByText("1 of 5")).toBeInTheDocument();
    await user.keyboard("u");
    expect(await screen.findByRole("heading", { level: 1 })).toHaveTextContent("Is this Ana Pérez?");
    expect(screen.getByRole("status")).toHaveTextContent("Answer undone. Back to face 1 of 5.");
    await waitFor(() => expect(calls).toEqual(["decide:1:skip", "undo:1"]));
  });

  it("Ctrl+Z undoes a confirmation", async () => {
    const user = userEvent.setup();
    renderReview();
    await question();
    await user.keyboard("y");
    await screen.findByText("2 of 5");
    await user.keyboard("{Control>}z{/Control}");
    expect(await screen.findByText("1 of 5")).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Is this Ana Pérez?");
    await waitFor(() => expect(calls).toEqual(["decide:1:confirm:1", "undo:1"]));
    // The backend really took it back.
    expect((await mock.api.reviewQueue(false, 0, 10)).total).toBe(5);
  });

  it("has nothing to undo at the start", async () => {
    renderReview();
    await question();
    expect(screen.getByRole("button", { name: /Undo/ })).toBeDisabled();
  });

  it("finishes calmly when every face is answered, and U still undoes the last one", async () => {
    install(2);
    const user = userEvent.setup();
    const { onSeePeople } = renderReview();
    await question();
    await user.keyboard("y");
    await user.keyboard("y");
    const done = await screen.findByRole("heading", { level: 1, name: "Everything is checked" });
    await expectFocus(done);
    expect(screen.getByText("You checked 2 faces.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "See people" }));
    expect(onSeePeople).toHaveBeenCalled();

    await user.keyboard("u");
    expect(await screen.findByRole("heading", { level: 1 })).toHaveTextContent("Is this Juan Gómez?");
  });

  it("Escape leaves, and the answers given are already saved", async () => {
    const user = userEvent.setup();
    const { onLeave } = renderReview();
    await question();
    await user.keyboard("y");
    await user.keyboard("{Escape}");
    expect(onLeave).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(calls).toEqual(["decide:1:confirm:1"]));
  });

  it("ignores a held key so one press answers one face", async () => {
    const user = userEvent.setup();
    renderReview();
    await question();
    await user.keyboard("{y>3/}"); // repeats
    await screen.findByText("2 of 5");
    await waitFor(() => expect(calls.length).toBeLessThanOrEqual(1));
  });

  it("brings the face back and says so when saving an answer fails", async () => {
    const user = userEvent.setup();
    renderReview();
    await question();
    const failing = vi.spyOn(mock.api, "decideFace");
    installBackend({
      api: { ...mock.api, decideFace: () => Promise.reject(new ApiError({ code: "database", message: "No." })) },
      thumbUrl: mock.thumbUrl,
    } as unknown as Backend);
    await user.keyboard("y");
    expect(await screen.findByText(/could not be saved/)).toBeInTheDocument();
    expect(await screen.findByRole("heading", { level: 1 })).toHaveTextContent("Is this Ana Pérez?");
    expect(screen.getByText("1 of 5")).toBeInTheDocument();
    failing.mockRestore();
  });

  it("shows a calm placeholder when a picture cannot be loaded", async () => {
    renderReview();
    await question();
    const photo = screen.getByAltText("The photo where this face appears");
    photo.dispatchEvent(new Event("error"));
    const placeholder = await screen.findByRole("img", { name: /can't be shown/ });
    expect(within(placeholder).getByText("No picture")).toBeInTheDocument();
  });

  it("explains a loading failure with the plain sentence and a way back", async () => {
    const user = userEvent.setup();
    installBackend({
      api: { reviewQueue: () => Promise.reject(new ApiError({ code: "database", message: "The data could not be read." })) },
      thumbUrl: mock.thumbUrl,
    } as unknown as Backend);
    const { onLeave } = renderReview();
    expect(await screen.findByText("The data could not be read.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Back to results" }));
    expect(onLeave).toHaveBeenCalled();
  });

  it("keeps loading more faces as the queue runs low", async () => {
    install(70);
    const user = userEvent.setup();
    renderReview();
    await question();
    for (let i = 0; i < 55; i++) await user.keyboard("y");
    expect(await screen.findByText("56 of 70")).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1 })).toBeInTheDocument();
  });
});
