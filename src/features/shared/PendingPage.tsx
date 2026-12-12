import type { PageId } from "../../app/navigation";
import { navigationItems } from "../../app/navigation";

export function PendingPage({ pageId }: { pageId: PageId }) {
  const label = navigationItems.find((item) => item.id === pageId)?.label ?? pageId;

  return (
    <div className="page pending-page">
      <h1>{label}</h1>
      <p>This page has yet to connect to the control engine. It cannot send hardware commands.</p>
    </div>
  );
}
