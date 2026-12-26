import { DurableObject } from "cloudflare:workers";

const MAX_ITEMS = 2000;
const MAX_BODY = 4096;
const MAX_WRITES_PER_MINUTE = 40;
const SEED: Array<[string, string]> = [
  ["蓝鹰阵营榴弹炮对工事伤害倍率是多少？", "300%"],
  ["赤熊阵营火箭炮对工事伤害倍率是多少？", "350%"],
  ["战斗机的干扰能力会影响轰炸机的：", "轰炸伤害"],
  ["一天最多可以进行多少次战役快速补给？", "9"],
  ["升级研究所建筑最多可以提升多少研究速度？", "30%"],
  ["联盟军演的一场战斗持续多长时间?", "15分钟"],
  ["联盟军演活动期间，可以通过哪种方式获得军演捐献道具?", "消耗体力"],
  ["辖区事务每周哪一天的所有阶段均为“部队培养”？", "星期四"],
  ["雷达任务存储数量未达上限时，系统每隔多久补充一批任务？", "6小时"],
  ["已经完成但尚未领取奖励的雷达任务，会怎样处理?", "被新出现的任务替换"],
  ["获取雷达任务时，未加入联盟的指挥官无法刷出哪种任务?", "战斗演练"],
  ["联盟军演战斗开始后，共有多少个军演建筑可以进攻?", "4个"],
  ["雷达达到多少级后，会解锁批量领取和一键完成功能?", "8级"],
];

type LearnedItem = {
  id: number;
  version: string;
  question: string;
  answer: string;
};

type LearnedRow = {
  id: number;
  question: string;
  answer: string;
};

export class QuizBank extends DurableObject<Env> {
  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    ctx.blockConcurrencyWhile(async () => {
      this.ctx.storage.sql.exec(`
        CREATE TABLE IF NOT EXISTS learned (
          id INTEGER PRIMARY KEY AUTOINCREMENT,
          question TEXT NOT NULL UNIQUE,
          answer TEXT NOT NULL,
          updated_at INTEGER NOT NULL
        )
      `);
      this.ctx.storage.sql.exec(`
        CREATE TABLE IF NOT EXISTS writes (
          ts INTEGER NOT NULL
        )
      `);
      const count = this.ctx.storage.sql.exec<{ n: number }>("SELECT COUNT(*) AS n FROM learned").one().n;
      if (count === 0) {
        const now = Date.now();
        for (const [question, answer] of SEED) {
          this.ctx.storage.sql.exec(
            "INSERT INTO learned (question, answer, updated_at) VALUES (?, ?, ?)",
            question,
            answer,
            now,
          );
        }
      }
    });
  }

  list(): LearnedItem[] {
    const rows = this.ctx.storage.sql
      .exec<LearnedRow>("SELECT id, question, answer FROM learned ORDER BY id")
      .toArray();
    return rows.map((row) => ({
      id: row.id,
      version: "learned",
      question: row.question,
      answer: row.answer,
    }));
  }

  upsert(question: string, answer: string): { count: number; updated: boolean } {
    const now = Date.now();
    this.ctx.storage.sql.exec("DELETE FROM writes WHERE ts < ?", now - 60_000);
    const recent = this.ctx.storage.sql
      .exec<{ n: number }>("SELECT COUNT(*) AS n FROM writes")
      .one().n;
    if (recent >= MAX_WRITES_PER_MINUTE) {
      throw new Error("rate_limited");
    }

    const existing = this.ctx.storage.sql
      .exec<{ id: number; answer: string }>(
        "SELECT id, answer FROM learned WHERE question = ?",
        question,
      )
      .toArray()[0];

    if (existing) {
      if (existing.answer !== answer) {
        this.ctx.storage.sql.exec(
          "UPDATE learned SET answer = ?, updated_at = ? WHERE id = ?",
          answer,
          now,
          existing.id,
        );
      }
      this.ctx.storage.sql.exec("INSERT INTO writes (ts) VALUES (?)", now);
      return { count: this.count(), updated: existing.answer !== answer };
    }

    if (this.count() >= MAX_ITEMS) {
      throw new Error("bank_full");
    }
    this.ctx.storage.sql.exec(
      "INSERT INTO learned (question, answer, updated_at) VALUES (?, ?, ?)",
      question,
      answer,
      now,
    );
    this.ctx.storage.sql.exec("INSERT INTO writes (ts) VALUES (?)", now);
    return { count: this.count(), updated: true };
  }

  private count(): number {
    return this.ctx.storage.sql.exec<{ n: number }>("SELECT COUNT(*) AS n FROM learned").one().n;
  }
}

type UpdateManifest = {
  version: string;
  notes: string;
  sha256: string;
  size: number;
  parts: number;
};

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (request.method === "OPTIONS") {
      return new Response(null, { headers: corsHeaders() });
    }
    if (url.pathname === "/app/latest") {
      return serveLatest(env);
    }
    const chunk = url.pathname.match(/^\/app\/setup\/(\d+)$/);
    if (chunk) {
      return serveSetupChunk(env, Number(chunk[1]));
    }
    if (url.pathname !== "/learned") {
      return json({ error: "not_found" }, 404);
    }

    const stub = env.QUIZ_BANK.getByName("shared");
    if (request.method === "GET") {
      const items = await stub.list();
      return json(items, 200, { "Cache-Control": "public, max-age=15" });
    }
    if (request.method !== "POST") {
      return json({ error: "method_not_allowed" }, 405);
    }

    const token = request.headers.get("Authorization")?.replace(/^Bearer\s+/i, "") ?? "";
    if (!(await verifyToken(token, env.UPLOAD_TOKEN))) {
      return json({ error: "unauthorized" }, 401);
    }

    const length = Number(request.headers.get("Content-Length") ?? "0");
    if (length > MAX_BODY) {
      return json({ error: "payload_too_large" }, 413);
    }
    let payload: unknown;
    try {
      payload = await request.json();
    } catch {
      return json({ error: "invalid_json" }, 400);
    }
    const parsed = parseUpload(payload);
    if (!parsed) {
      return json({ error: "invalid_item" }, 400);
    }

    try {
      const result = await stub.upsert(parsed.question, parsed.answer);
      console.log(JSON.stringify({ event: "learned_upsert", updated: result.updated, count: result.count }));
      return json({ ok: true, ...result });
    } catch (err) {
      const message = err instanceof Error ? err.message : "upsert_failed";
      const status = message === "rate_limited" ? 429 : message === "bank_full" ? 507 : 500;
      console.log(JSON.stringify({ event: "learned_upsert_failed", message }));
      return json({ error: message }, status);
    }
  },
} satisfies ExportedHandler<Env>;

function parseUpload(payload: unknown): { question: string; answer: string } | null {
  if (!payload || typeof payload !== "object") {
    return null;
  }
  const row = payload as { question?: unknown; answer?: unknown };
  const question = typeof row.question === "string" ? row.question.trim() : "";
  const answer = typeof row.answer === "string" ? row.answer.trim() : "";
  if (question.length < 6 || question.length > 180 || answer.length < 1 || answer.length > 80) {
    return null;
  }
  if (isLobbyText(question) || isLobbyText(answer)) {
    return null;
  }
  return { question, answer };
}

function isLobbyText(text: string): boolean {
  return ["深夜已至", "报名人数", "积分进度", "参与联盟答", "联盟积分奖励", "个人积分进度"].some((needle) =>
    text.includes(needle),
  );
}

async function verifyToken(provided: string, expected: string): Promise<boolean> {
  const encoder = new TextEncoder();
  const [providedHash, expectedHash] = await Promise.all([
    crypto.subtle.digest("SHA-256", encoder.encode(provided)),
    crypto.subtle.digest("SHA-256", encoder.encode(expected)),
  ]);
  return crypto.subtle.timingSafeEqual(providedHash, expectedHash);
}

async function serveLatest(env: Env): Promise<Response> {
  const manifest = await env.APP_UPDATES.get<UpdateManifest>("latest", "json");
  if (!manifest?.version || !manifest.parts) {
    return json({ error: "no_update" }, 404);
  }
  return json(manifest, 200, { "Cache-Control": "public, max-age=30" });
}

async function serveSetupChunk(env: Env, index: number): Promise<Response> {
  const manifest = await env.APP_UPDATES.get<UpdateManifest>("latest", "json");
  if (!manifest || index < 0 || index >= manifest.parts) {
    return json({ error: "not_found" }, 404);
  }
  const body = await env.APP_UPDATES.get(`setup:${manifest.version}:${index}`, "stream");
  if (!body) {
    return json({ error: "missing_chunk" }, 404);
  }
  return new Response(body, {
    headers: {
      ...corsHeaders(),
      "Content-Type": "application/octet-stream",
      "Cache-Control": "public, max-age=300",
    },
  });
}

function corsHeaders(): HeadersInit {
  return {
    "Access-Control-Allow-Origin": "*",
    "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
    "Access-Control-Allow-Headers": "Authorization, Content-Type",
  };
}

function json(body: unknown, status = 200, extra: HeadersInit = {}): Response {
  return Response.json(body, {
    status,
    headers: { ...corsHeaders(), ...extra },
  });
}
