import { CardsService } from "@/client/sdk.gen"

export function AddCard() {
  return <button onClick={() => CardsService.createCard({ body: { title: "New" } })}>Add</button>
}
