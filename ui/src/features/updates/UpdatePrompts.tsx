import { UpdateBanner } from "./UpdateBanner";
import { UpdateConsentDialog } from "./UpdateConsentDialog";

/** Everything about the optional update check that lives outside Settings; mounted once, in `App`. */
export function UpdatePrompts() {
  return (
    <>
      <UpdateConsentDialog />
      <UpdateBanner />
    </>
  );
}
