import { CardsService } from "@/client/sdk.gen"

export function DeleteCard({ id }: { id: number }) {
  return <button onClick={() => CardsService.deleteCard({ path: { card_id: id } })}>Delete</button>
}
