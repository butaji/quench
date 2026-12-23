import {z} from "zod";
const user = z.object({id: z.number().int().positive(), name: z.string().min(2).max(20), role: z.enum(["admin", "user"]), tags: z.array(z.string()), address: z.object({city: z.string(), zip: z.string().regex(/^\d{5}$/)}).optional()});
const rows = []; for (let i = 0; i < 100; i++) rows.push({id: i, name: "user" + i, role: i % 3 ? "user" : "admin", tags: ["a", "b"], address: {city: "Oslo", zip: i % 7 ? "12345" : "12"}});
export default () => { let n = 0; for (const r of rows) if (user.safeParse(r).success) n++; return n; };
