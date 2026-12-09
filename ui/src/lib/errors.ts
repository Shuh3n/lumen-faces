import { ApiError } from "../api";

/** What the UI keeps of an error: the stable code (for branching) and the safe message. */
export interface UserError {
  code: string;
  message: string;
}

/** Never leaks `Error.message` of unexpected failures: those are not written for users. */
export function toUserError(error: unknown): UserError {
  if (error instanceof ApiError) return { code: error.code, message: error.message };
  return { code: "unknown", message: "" };
}
