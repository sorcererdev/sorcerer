(* Audit. *)
type held = { value : unit }

(* The helper. *)
let todo_helper (held : held) =
  let limit = failwith "hole limit: the largest value allowed" in
  failwith "hole body: what the helper does with held under limit"
