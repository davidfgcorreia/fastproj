import { createFileRoute } from "@tanstack/react-router"

import { CardsService } from "@/client/sdk.gen"
import { DeleteCard } from "@/components/DeleteCard"
import { tabs } from "@/components/tabs"

export const Route = createFileRoute("/cards")({ component: Cards })

function cardsQuery() {
  return { queryKey: ["cards"], queryFn: () => CardsService.listCards() }
}

function Cards() {
  const query = cardsQuery()
  return (
    <main>
      {tabs.map((tab) => (
        <tab.component key={tab.title} />
      ))}
      {String(query.queryKey)}
      <DeleteCard id={1} />
    </main>
  )
}
