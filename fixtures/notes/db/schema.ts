import { integer, pgTable, text } from "drizzle-orm/pg-core";

export const auditLog = pgTable("audit_log", {
  id: integer("id").primaryKey(),
  text: text("text"),
});

export const members = pgTable("members", { id: integer("id").primaryKey() });
