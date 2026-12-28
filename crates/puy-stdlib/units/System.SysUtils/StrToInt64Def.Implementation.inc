function StrToInt64Def(const S: string; const Default: Int64): Int64;
begin
  if not Int64.TryParse(S, Result) then
    Result := Default;
end;

function TryStrToInt64(const S: string; out Value: Int64): Boolean;
begin
  Result := Int64.TryParse(S, Value);
end;
