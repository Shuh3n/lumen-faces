// Dev-only fake review data for the browser mock: a review queue, people with photos, undo,
// calibration, and generated placeholder images (SVG data URLs). Nothing here is real or
// shipped: see the dynamic import in main.tsx. Also used by the review screen tests.
import {
  type Api,
  ApiError,
  type CalibrationDto,
  type Decisions,
  type FaceDecision,
  type PersonDto,
  type ReviewItemDto,
  type Strictness,
  type ThumbKind,
} from "../api";

export const MOCK_NAMES = [
  "Ana Pérez",
  "Juan Gómez",
  "Lucía Díaz",
  "Mateo Ruiz",
  "Sofía Mora",
  "Pablo Vega",
  "Valentina Cruz",
  "Diego Soto",
  "Camila Rojas",
  "Tomás Vera",
  "Martina Luna",
  "Andrés Paz",
];

const STANDARD: Strictness = { high: 0.45, low: 0.3 };
const LEARNED: Strictness = { high: 0.54, low: 0.34 };
const LABELS_NEEDED = 20;
const PHOTOS_PER_PERSON = 26;

type Status = "review" | "auto" | "manual" | "rejected";

interface MockFace {
  id: number;
  status: Status;
  person: number | null;
  candidates: number[];
  skippedAt: number | null;
}

interface Undoable {
  faceId: number;
  before: Pick<MockFace, "status" | "person" | "skippedAt">;
}

export interface MockReviewHooks {
  decisions: () => Decisions;
  setDecisions: (next: Decisions) => void;
}

export interface MockReview {
  /** Starts over with `people` people and `review` faces waiting for a person to look at. */
  reset: (options: { people: number; review: number }) => void;
  /** Someone was given a name (an unnamed person): they join the people with a few photos. */
  addPerson: (name: string, photos: number) => number;
  /** The person was removed from the project: their faces go back to "not sure". */
  removePerson: (id: number) => { releasedFaces: number };
  /** The face data was deleted: every face is gone, the people (names) stay. */
  purge: () => { faces: number };
  api: Pick<
    Api,
    | "reviewQueue"
    | "decideFace"
    | "undoDecisions"
    | "peopleList"
    | "personGallery"
    | "calibrationSuggestion"
    | "applyCalibration"
    | "resetCalibration"
  >;
  thumbUrl: (kind: ThumbKind, id: number) => string;
}

const fail = (code: string, message: string): never => {
  throw new ApiError({ code, message });
};

export function createMockReview(hooks: MockReviewHooks): MockReview {
  let people = 0;
  let faces: MockFace[] = [];
  let undo: Undoable[] = [];
  let clock = 0;
  let customized = false;
  let removed = new Set<number>();
  let named = new Map<number, string>();

  const byId = (id: number) => faces.find((f) => f.id === id) ?? fail("database", "The project data could not be read or saved.");
  const nameOf = (person: number) =>
    named.get(person) ?? MOCK_NAMES[(person - 1) % MOCK_NAMES.length] ?? `Person ${person}`;

  const count = (status: Status) => faces.filter((f) => f.status === status).length;
  // The project summary may count more faces than this mock invents; keep its numbers and
  // only move them by what the person does here.
  let offset: Pick<Decisions, "auto" | "review" | "manual" | "rejected"> = { auto: 0, review: 0, manual: 0, rejected: 0 };
  const syncDecisions = () => {
    hooks.setDecisions({
      ...hooks.decisions(),
      auto: count("auto") + offset.auto,
      review: count("review") + offset.review,
      manual: count("manual") + offset.manual,
      rejected: count("rejected") + offset.rejected,
    });
  };

  function reset({ people: peopleCount, review }: { people: number; review: number }) {
    people = peopleCount;
    clock = 0;
    undo = [];
    customized = false;
    removed = new Set();
    named = new Map();
    faces = [];
    for (let k = 0; k < review; k++) {
      const first = (k % Math.max(people, 1)) + 1;
      const wanted = Math.min(people, 1 + (k % 3));
      const candidates = Array.from({ length: wanted }, (_, i) => ((first - 1 + i) % people) + 1);
      faces.push({ id: k + 1, status: "review", person: null, candidates, skippedAt: null });
    }
    for (let p = 1; p <= people; p++) {
      for (let i = 0; i < PHOTOS_PER_PERSON; i++) {
        faces.push({ id: 10_000 + p * 100 + i, status: "auto", person: p, candidates: [], skippedAt: null });
      }
    }
    const shown = hooks.decisions();
    offset = {
      auto: shown.auto - count("auto"),
      review: shown.review - count("review"),
      manual: shown.manual - count("manual"),
      rejected: shown.rejected - count("rejected"),
    };
  }

  function addPerson(name: string, photos: number) {
    people += 1;
    named.set(people, name);
    for (let i = 0; i < photos; i++) {
      faces.push({ id: 10_000 + people * 100 + i, status: "auto", person: people, candidates: [], skippedAt: null });
    }
    syncDecisions();
    return people;
  }

  function removePerson(id: number) {
    removed.add(id);
    let releasedFaces = 0;
    for (const face of faces) {
      face.candidates = face.candidates.filter((candidate) => candidate !== id);
      if (face.person === id) {
        Object.assign(face, { status: "review" as Status, person: null, skippedAt: null });
        releasedFaces++;
      }
    }
    undo = [];
    syncDecisions();
    return { releasedFaces };
  }

  function purge() {
    const before = faces.length;
    faces = [];
    undo = [];
    offset = { auto: 0, review: 0, manual: 0, rejected: 0 };
    hooks.setDecisions({ auto: 0, review: 0, unknown: 0, manual: 0, rejected: 0 });
    return { faces: before };
  }

  const queue = () =>
    faces
      .filter((f) => f.status === "review")
      .sort((a, b) => (a.skippedAt ?? 0) - (b.skippedAt ?? 0) || a.id - b.id);

  const gallery = (person: number) =>
    faces
      .filter((f) => f.person === person && (f.status === "auto" || f.status === "manual"))
      .sort((a, b) => Number(a.status === "manual") - Number(b.status === "manual") || a.id - b.id);

  /** Their most trustworthy face, like the backend: a confirmed one, else the last automatic. */
  const picture = (person: number) => gallery(person).at(-1)?.id ?? null;

  const toItem = (face: MockFace): ReviewItemDto => ({
    faceId: face.id,
    photoId: face.id,
    unknown: false,
    lowQuality: face.id % 9 === 0,
    candidates: face.candidates.map((person) => ({
      personId: person,
      name: nameOf(person),
      referenceFaceId: picture(person),
    })),
  });

  const labels = () => faces.filter((f) => f.status === "manual" || f.status === "rejected").length;

  const calibration = (): CalibrationDto => {
    const given = labels();
    return {
      labels: given,
      moreNeeded: Math.max(0, LABELS_NEEDED - given),
      current: customized ? LEARNED : STANDARD,
      suggested: given >= LABELS_NEEDED ? LEARNED : null,
      customized,
    };
  };

  const summary = () => {
    const { auto, review, unknown } = hooks.decisions();
    return { auto, review, unknown };
  };

  const api: MockReview["api"] = {
    async reviewQueue(_includeUnknown, offset, limit) {
      const all = queue();
      return { items: all.slice(offset, offset + limit).map(toItem), total: all.length, undoDepth: undo.length };
    },
    async decideFace(faceId, decision: FaceDecision) {
      const face = byId(faceId);
      undo.push({ faceId, before: { status: face.status, person: face.person, skippedAt: face.skippedAt } });
      if (decision.kind === "confirm") {
        face.status = "manual";
        face.person = decision.personId;
        face.skippedAt = null;
      } else if (decision.kind === "reject") {
        face.status = "rejected";
        face.person = null;
        face.skippedAt = null;
      } else {
        face.skippedAt = ++clock;
      }
      syncDecisions();
      return undo.length;
    },
    async undoDecisions(n) {
      const changed: number[] = [];
      for (let i = 0; i < n; i++) {
        const last = undo.pop();
        if (!last) break;
        Object.assign(byId(last.faceId), last.before);
        changed.push(last.faceId);
      }
      syncDecisions();
      return { faces: changed, undoDepth: undo.length };
    },
    async peopleList(): Promise<PersonDto[]> {
      return Array.from({ length: people }, (_, i) => i + 1)
        .filter((id) => !removed.has(id))
        .map((id) => ({
          id,
          name: nameOf(id),
          group: null,
          photoCount: gallery(id).length,
          representativeFaceId: picture(id),
        }));
    },
    async personGallery(personId, offset, limit) {
      const all = gallery(personId);
      return {
        total: all.length,
        items: all.slice(offset, offset + limit).map((f) => ({ faceId: f.id, photoId: f.id, confirmed: f.status === "manual" })),
      };
    },
    async calibrationSuggestion() {
      return calibration();
    },
    async applyCalibration() {
      if (calibration().suggested === null) {
        fail("not_enough_answers", "Lumen needs a few more of your answers before it can adjust itself.");
      }
      customized = true;
      return summary();
    },
    async resetCalibration() {
      customized = false;
      return summary();
    },
  };

  return { reset, addPerson, removePerson, purge, api, thumbUrl };
}

// ------------------------------------------------------------ placeholder images

const SKIN = ["#f1c9a5", "#e0ac84", "#c68863", "#a8683f", "#7d4a2b", "#f6d7be"];
const HAIR = ["#2b1d14", "#5a3a22", "#8a5a2b", "#c9a15a", "#1c1c1c", "#7a7a7a"];
const SHIRT = ["#0e5e5b", "#a12a2a", "#2b6b3c", "#4a4a9a", "#b9770e", "#6b3a7a"];

function pick<T>(list: readonly T[], seed: number, salt: number): T {
  return list[Math.abs(Math.imul(seed + 1, 2654435761) + salt * 40503) % list.length] as T;
}

function dataUrl(svg: string): string {
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

function personSvg(seed: number, x: number, y: number, scale: number): string {
  const skin = pick(SKIN, seed, 1);
  const hair = pick(HAIR, seed, 2);
  const shirt = pick(SHIRT, seed, 3);
  return `<g transform="translate(${x} ${y}) scale(${scale})">
    <path d="M-52 80 C-52 40 52 40 52 80 L52 110 L-52 110 Z" fill="${shirt}"/>
    <rect x="-9" y="26" width="18" height="22" fill="${skin}"/>
    <ellipse cx="0" cy="0" rx="34" ry="40" fill="${skin}"/>
    <path d="M-36 -6 C-38 -48 38 -48 36 -6 C26 -26 -26 -26 -36 -6 Z" fill="${hair}"/>
    <circle cx="-13" cy="2" r="4" fill="#26211b"/><circle cx="13" cy="2" r="4" fill="#26211b"/>
    <path d="M-12 20 Q0 30 12 20" stroke="#26211b" stroke-width="3" fill="none" stroke-linecap="round"/>
  </g>`;
}

/** A cartoon face on a soft background; the same number always draws the same face. */
function faceImage(id: number): string {
  const bg = pick(["#ddf0ee", "#fff1d2", "#e3f1e5", "#f3ede2", "#fbe6e3"], id, 4);
  return dataUrl(
    `<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256"><rect width="256" height="256" fill="${bg}"/>${personSvg(id, 128, 112, 1.9)}</svg>`,
  );
}

/** A little group scene, standing in for a photo. */
function photoImage(id: number): string {
  const sky = pick(["#bfe3f0", "#f7d9a8", "#d3e8c8", "#e4d3ee"], id, 5);
  const people = [0, 1, 2].map((i) => personSvg(id * 7 + i, 70 + i * 90, 120, 0.8)).join("");
  return dataUrl(
    `<svg xmlns="http://www.w3.org/2000/svg" width="320" height="213" viewBox="0 0 320 213"><rect width="320" height="213" fill="${sky}"/><rect y="150" width="320" height="63" fill="#8fb27a"/>${people}</svg>`,
  );
}

function thumbUrl(kind: ThumbKind, id: number): string {
  // Some photos "live on an unplugged drive": their thumbnail fails, to show the placeholder.
  if (kind === "photo" && id % 11 === 0) return "/__missing__/thumb.jpg";
  return kind === "face" ? faceImage(id) : photoImage(id);
}
