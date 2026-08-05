import { describe, it, expect } from "vitest";
import { parseExpression, parseQuery, type Expr, type Source } from "./parser";

// Helpers to keep the expected trees readable.
const lit = (v: unknown): Expr => ({ t: "lit", v });
const vr = (name: string): Expr => ({ t: "var", name });
const bin = (op: string, l: Expr, r: Expr): Expr => ({ t: "binary", op, l, r });

describe("tokenizer", () => {
  it("reads numbers, strings, booleans and null", () => {
    expect(parseExpression("42")).toEqual(lit(42));
    expect(parseExpression("3.5")).toEqual(lit(3.5));
    expect(parseExpression('"hello"')).toEqual(lit("hello"));
    expect(parseExpression("'hello'")).toEqual(lit("hello"));
    expect(parseExpression("true")).toEqual(lit(true));
    expect(parseExpression("FALSE")).toEqual(lit(false));
    expect(parseExpression("null")).toEqual(lit(null));
  });

  it("honors backslash escapes inside strings", () => {
    expect(parseExpression('"a\\"b"')).toEqual(lit('a"b'));
  });

  it("reads wikilinks with alias and subpath", () => {
    expect(parseExpression("[[Note]]")).toEqual({
      t: "link",
      name: "Note",
      subpath: null,
      display: null,
    });
    expect(parseExpression("[[Note#Heading|Label]]")).toEqual({
      t: "link",
      name: "Note",
      subpath: "Heading",
      display: "Label",
    });
  });

  it("does not hang on an unterminated wikilink", () => {
    expect(parseExpression("[[Note")).toEqual({
      t: "link",
      name: "Note",
      subpath: null,
      display: null,
    });
  });
});

describe("expression precedence", () => {
  it("binds * tighter than +", () => {
    expect(parseExpression("1 + 2 * 3")).toEqual(bin("+", lit(1), bin("*", lit(2), lit(3))));
  });

  it("binds comparison looser than arithmetic", () => {
    expect(parseExpression("a + 1 > 2")).toEqual(bin(">", bin("+", vr("a"), lit(1)), lit(2)));
  });

  it("binds and tighter than or", () => {
    expect(parseExpression("a or b and c")).toEqual(
      bin("or", vr("a"), bin("and", vr("b"), vr("c")))
    );
  });

  it("groups with parentheses", () => {
    expect(parseExpression("(1 + 2) * 3")).toEqual(bin("*", bin("+", lit(1), lit(2)), lit(3)));
  });

  it("is left-associative for same-precedence operators", () => {
    expect(parseExpression("1 - 2 - 3")).toEqual(bin("-", bin("-", lit(1), lit(2)), lit(3)));
  });

  it("normalizes <> to !=", () => {
    expect(parseExpression("a <> 1")).toEqual(bin("!=", vr("a"), lit(1)));
  });

  it("accepts && and || as aliases", () => {
    expect(parseExpression("a && b")).toEqual(bin("and", vr("a"), vr("b")));
    expect(parseExpression("a || b")).toEqual(bin("or", vr("a"), vr("b")));
  });
});

describe("unary, postfix and calls", () => {
  it("parses negation and not", () => {
    expect(parseExpression("-a")).toEqual({ t: "unary", op: "-", e: vr("a") });
    expect(parseExpression("!a")).toEqual({ t: "unary", op: "not", e: vr("a") });
    expect(parseExpression("not a")).toEqual({ t: "unary", op: "not", e: vr("a") });
  });

  it("parses member access and indexing, chained", () => {
    expect(parseExpression("file.name")).toEqual({ t: "member", obj: vr("file"), name: "name" });
    expect(parseExpression('row["a"].b')).toEqual({
      t: "member",
      obj: { t: "index", obj: vr("row"), idx: lit("a") },
      name: "b",
    });
  });

  it("parses calls with zero, one and many arguments", () => {
    expect(parseExpression("length()")).toEqual({ t: "call", name: "length", args: [] });
    expect(parseExpression("LOWER(x)")).toEqual({ t: "call", name: "lower", args: [vr("x")] });
    expect(parseExpression("choice(a, 1, 2)")).toEqual({
      t: "call",
      name: "choice",
      args: [vr("a"), lit(1), lit(2)],
    });
  });

  it("parses list literals", () => {
    expect(parseExpression("[1, 2]")).toEqual({ t: "list", items: [lit(1), lit(2)] });
    expect(parseExpression("[]")).toEqual({ t: "list", items: [] });
  });
});

describe("parseQuery: heads", () => {
  it("defaults to LIST for an unknown head", () => {
    expect(parseQuery("SOMETHING").type).toBe("LIST");
  });

  it("reads TABLE columns with implicit and explicit headers", () => {
    const q = parseQuery('TABLE file.name, rating AS "Score"');
    expect(q.type).toBe("TABLE");
    expect(q.columns.map((c) => c.header)).toEqual(["name", "Score"]);
  });

  it("handles TABLE WITHOUT ID", () => {
    const q = parseQuery("TABLE WITHOUT ID file.name");
    expect(q.withoutId).toBe(true);
    expect(q.columns).toHaveLength(1);
  });

  it("reads a LIST expression, and leaves it null when absent", () => {
    expect(parseQuery("LIST file.name").listExpr).toEqual({
      t: "member",
      obj: vr("file"),
      name: "name",
    });
    expect(parseQuery("LIST").listExpr).toBeNull();
    // A clause keyword right after the head is not a list expression.
    expect(parseQuery("LIST FROM #x").listExpr).toBeNull();
  });

  it("reads a CALENDAR expression", () => {
    expect(parseQuery("CALENDAR file.day").calendarExpr).toEqual({
      t: "member",
      obj: vr("file"),
      name: "day",
    });
  });
});

describe("parseQuery: FROM sources", () => {
  const from = (s: string): Source | null => parseQuery(`LIST FROM ${s}`).from;

  it("parses tags, folders and links", () => {
    expect(from("#project")).toEqual({ s: "tag", tag: "project" });
    expect(from('"Daily"')).toEqual({ s: "folder", path: "Daily" });
    expect(from("[[Note]]")).toEqual({ s: "incoming", link: "Note" });
    expect(from("[[]]")).toEqual({ s: "this" });
    expect(from("outgoing([[Note]])")).toEqual({ s: "outgoing", link: "Note" });
  });

  it("parses negation with both `-` and `not`", () => {
    expect(from("-#archive")).toEqual({ s: "not", a: { s: "tag", tag: "archive" } });
    expect(from("not #archive")).toEqual({ s: "not", a: { s: "tag", tag: "archive" } });
  });

  it("binds source AND tighter than OR", () => {
    expect(from("#a or #b and #c")).toEqual({
      s: "or",
      a: { s: "tag", tag: "a" },
      b: { s: "and", a: { s: "tag", tag: "b" }, b: { s: "tag", tag: "c" } },
    });
  });

  it("respects parentheses in sources", () => {
    expect(from("(#a or #b) and #c")).toEqual({
      s: "and",
      a: { s: "or", a: { s: "tag", tag: "a" }, b: { s: "tag", tag: "b" } },
      b: { s: "tag", tag: "c" },
    });
  });

  it("is null when there is no FROM", () => {
    expect(parseQuery("LIST").from).toBeNull();
  });
});

describe("parseQuery: commands", () => {
  it("parses WHERE", () => {
    const q = parseQuery("LIST WHERE rating > 3");
    expect(q.commands).toEqual([{ k: "where", e: bin(">", vr("rating"), lit(3)) }]);
  });

  it("parses SORT with direction, defaulting to asc", () => {
    const q = parseQuery("LIST SORT file.name DESC, rating");
    expect(q.commands).toEqual([
      {
        k: "sort",
        keys: [
          { expr: { t: "member", obj: vr("file"), name: "name" }, dir: "desc" },
          { expr: vr("rating"), dir: "asc" },
        ],
      },
    ]);
  });

  it("parses GROUP BY with an optional alias", () => {
    expect(parseQuery("LIST GROUP BY status").commands).toEqual([
      { k: "group", e: vr("status"), as: "key" },
    ]);
    expect(parseQuery('LIST GROUP BY status AS "Bucket"').commands).toEqual([
      { k: "group", e: vr("status"), as: "Bucket" },
    ]);
  });

  it("parses FLATTEN, defaulting the alias to the expression header", () => {
    expect(parseQuery("LIST FLATTEN tags").commands).toEqual([
      { k: "flatten", e: vr("tags"), as: "tags" },
    ]);
    expect(parseQuery("LIST FLATTEN tags AS tag").commands).toEqual([
      { k: "flatten", e: vr("tags"), as: "tag" },
    ]);
  });

  it("parses LIMIT, and falls back to 0 for a non-numeric argument", () => {
    expect(parseQuery("LIST LIMIT 10").commands).toEqual([{ k: "limit", n: 10 }]);
    expect(parseQuery("LIST LIMIT abc").commands).toEqual([{ k: "limit", n: 0 }]);
  });

  it("keeps commands in source order", () => {
    const q = parseQuery("LIST FROM #a WHERE x SORT y LIMIT 5");
    expect(q.commands.map((c) => c.k)).toEqual(["where", "sort", "limit"]);
  });

  it("is case-insensitive for keywords", () => {
    const q = parseQuery("list from #a where x sort y desc limit 5");
    expect(q.type).toBe("LIST");
    expect(q.from).toEqual({ s: "tag", tag: "a" });
    expect(q.commands.map((c) => c.k)).toEqual(["where", "sort", "limit"]);
  });
});

describe("parseQuery: malformed input", () => {
  // The parser is called on every keystroke in the Dataview builder, so a
  // half-typed query has to come back as a value rather than throw.
  const partials = [
    "",
    "TABLE",
    "TABLE ",
    "TABLE file.name,",
    "TABLE file.name AS",
    "LIST FROM",
    "LIST FROM #",
    "LIST FROM (",
    "LIST WHERE",
    "LIST WHERE x >",
    "LIST SORT",
    "LIST GROUP BY",
    "LIST FLATTEN",
    "LIST LIMIT",
    "LIST WHERE (a + ",
    "TABLE a[0",
    'LIST WHERE x = "unterminated',
  ];

  for (const src of partials) {
    it(`survives ${JSON.stringify(src)}`, () => {
      expect(() => parseQuery(src)).not.toThrow();
      expect(parseQuery(src).type).toBeTruthy();
    });
  }
});
