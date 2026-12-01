// ===== Nullable<T> (docs/spec/stdlib/System/Nullable.md) =====

// The name in the messages: that of the instantiation without the unit (`Nullable<Integer>`)
class function Nullable<T>.TypeName: string;
begin
  Result := FullTypeName(Default(Nullable<T>));
  if Result.StartsWith('System.') then
    Result := Result.Substring(Length('System.'));
end;

function Nullable<T>.GetValue: T;
begin
  if not FHasValue then
    raise EInvalidOperation.Create('`' + Nullable<T>.TypeName + '` has no value');
  Result := FValue;
end;

function Nullable<T>.GetValueOrDefault: T;
begin
  Result := FValue;
end;

function Nullable<T>.GetValueOrDefault(const ADefault: T): T;
begin
  if FHasValue then
    Result := FValue
  else
    Result := ADefault;
end;

procedure Nullable<T>.Clear;
begin
  FHasValue := False;
  FValue := Default(T);
end;

class operator Nullable<T>.Implicit(const AValue: T): Nullable<T>;
begin
  Result := Default(Nullable<T>);
  Result.FHasValue := True;
  Result.FValue := AValue;
end;
