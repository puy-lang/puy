/// The number `S` as `StrToInt64` reads it, or `Default` where that raises.
function StrToInt64Def(const S: string; const Default: Int64): Int64;
/// `StrToInt64` that returns `False`, with `Value` 0, instead of raising.
function TryStrToInt64(const S: string; out Value: Int64): Boolean;
