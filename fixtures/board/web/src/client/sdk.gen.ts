import { client } from "./client.gen"

type Options = { path?: Record<string, unknown>; body?: unknown }

export class CardsService {
  public static listCards(options?: Options) {
    return client.get({ url: "/api/v1/cards/", ...options })
  }

  public static createCard(options: Options) {
    return client.post({ url: "/api/v1/cards/", ...options })
  }

  public static deleteCard(options: Options) {
    return client.delete({ url: "/api/v1/cards/{card_id}", ...options })
  }
}
