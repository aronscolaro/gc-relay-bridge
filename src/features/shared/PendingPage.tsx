import type { PageId } from "../../app/navigation";
import { navigationItems } from "../../app/navigation";

export function PendingPage({ pageId }: { pageId: PageId }) {
  const label = navigationItems.find((item) => item.id === pageId)?.label ?? pageId;

  return (
    <div className="page pending-page">
      <h1>{label}</h1>
      <p>
        Esta área já faz parte do shell, mas ainda não está conectada ao motor desta fase. Nenhum
        comando físico pode ser enviado por esta tela.
      </p>
    </div>
  );
}
