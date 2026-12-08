// The GUID routines (docs/spec/stdlib/System/TGUID.md chapter 3).

function CreateGUID(out Guid: TGUID): Integer;
begin
  Guid := TGUID.NewGuid;
  Result := 0;
end;

function GUIDToString(const Guid: TGUID): string;
begin
  Result := Guid.ToString;
end;

function StringToGUID(const S: string): TGUID;
begin
  Result := TGUID.Create(S);
end;

function IsEqualGUID(const Guid1, Guid2: TGUID): Boolean;
begin
  Result := Guid1 = Guid2;
end;
