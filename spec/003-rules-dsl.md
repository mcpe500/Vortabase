# SPEC 003 - Rules DSL and Compiler Contract (v1)

## 1) Tujuan

Rules DSL mendefinisikan policy akses collection yang dapat dikompilasi deterministik ke backend SQL (SQLite/Postgres) tanpa beda keputusan allow/deny.

## 2) Bentuk Rule

Setiap collection memiliki empat rule:

- `read`
- `create`
- `update`
- `delete`

Rule dievaluasi terhadap context:

- `auth.*`
- `record.*` (data sebelum perubahan)
- `new.*` (data sesudah perubahan, hanya create/update)

## 3) Grammar (EBNF)

```ebnf
expr        = or_expr ;
or_expr     = and_expr , { "or" , and_expr } ;
and_expr    = unary_expr , { "and" , unary_expr } ;
unary_expr  = [ "not" ] , primary ;
primary     = comparison | "(" , expr , ")" ;
comparison  = value , comp_op , value
            | value , "in" , "(" , value_list , ")"
            | value , "contains" , value
            | value , "like" , value
            | value , "is" , [ "not" ] , "null" ;
value_list  = value , { "," , value } ;
value       = identifier | string | number | boolean | "null" ;
identifier  = ("auth" | "record" | "new") , "." , name , { "." , name } ;
comp_op     = "==" | "!=" | ">" | ">=" | "<" | "<=" ;
```

## 4) Operator Semantics

- Precedence: `not` > `and` > `or`.
- `null` comparisons mengikuti SQL three-valued logic yang diseragamkan oleh compiler.
- `like` case-sensitivity diatur explicit by config; default case-sensitive untuk parity.
- `contains` untuk array/string terbatas sesuai type field.

## 5) Allowed Functions (v1)

Tidak ada fungsi arbitrary pada v1. Hanya predicate bawaan di grammar.

## 6) Compiler Contract

Langkah compiler wajib:

1. Parse string ke AST.
2. Validasi identifier terhadap schema.
3. Canonicalize AST (normalisasi constant, flatten and/or chains).
4. Emit SQL predicate + parameter binding aman.

Aturan emit:

- Tidak boleh string interpolation SQL mentah.
- Semua literal via prepared statements.
- `project_id = auth.project_id` selalu diinjeksi terpisah di query layer.

## 7) Enforcement Points

- `read/list`: rule menjadi predicate query.
- `create`: evaluasi terhadap `new`.
- `update`: evaluasi `record` dan `new` wajib lulus.
- `delete`: evaluasi `record`.

## 8) Error Handling

- Parse error -> `BAD_REQUEST`.
- Unknown field -> `UNPROCESSABLE`.
- Forbidden by rule -> `FORBIDDEN`.

## 9) Determinism Test Requirement

- Golden test: input DSL + context yang sama harus menghasilkan keputusan sama di SQLite dan Postgres.
- SQL emission snapshot diuji per backend untuk menjaga konsistensi compiler.
