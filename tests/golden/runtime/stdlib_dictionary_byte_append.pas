program StdlibDictionaryByteAppend;

// Adding entries whose keys, values or both are `Byte`s, held one byte each (docs/spec/bytecode.md
// 2.23 HashAppend, collections.md 7.3): every key from 0 to 255 across each growth of the
// capacity, then entries added again over the holes of removed ones, keep their values and the
// insertion order. The types held otherwise near `Byte` (a distinct type, a subrange, `ShortInt`,
// `Boolean`, `Char`) give the same results.

uses
  System.Generics.Collections,
  System.SysUtils;

type
  TOctet = type Byte;
  TSmall = 0..200;

procedure ByteKeys;
var
  D: TDictionary<Byte, string>;
  I, Wrong: Integer;
  Grown: string;
begin
  D := TDictionary<Byte, string>.Create;
  Grown := '';
  for I := 0 to 255 do
  begin
    var Before := D.Capacity;
    D.Add(Byte(255 - I), 'v' + IntToStr(I));
    if D.Capacity <> Before then
      Grown := Grown + ' ' + IntToStr(I) + ':' + IntToStr(D.Capacity);
  end;
  Wrong := 0;
  for I := 0 to 255 do
    if D[Byte(255 - I)] <> 'v' + IntToStr(I) then
      Inc(Wrong);
  WriteLn('byte keys: ', D.Count, ' wrong ', Wrong, ' grown', Grown);
  D.Free;
end;

procedure ByteValues;
var
  D: TDictionary<string, Byte>;
  I, Wrong: Integer;
begin
  D := TDictionary<string, Byte>.Create;
  for I := 0 to 999 do
    D.Add('k' + IntToStr(I), Byte(I and 255));
  D.AddOrSetValue('k7', 200);
  D.AddOrSetValue('new', 255);
  Wrong := 0;
  for I := 0 to 999 do
    if (I <> 7) and (D['k' + IntToStr(I)] <> I and 255) then
      Inc(Wrong);
  WriteLn(
    'byte values: ',
    D.Count,
    ' wrong ',
    Wrong,
    ' ',
    D['k7'],
    ' ',
    D['new'],
    ' ',
    D.TryAdd('new', 1),
    ' ',
    D['new']
  );
  D.Free;
end;

// Entries removed and added again: the new ones go last
procedure Holes;
var
  D: TDictionary<Byte, Byte>;
  I, Wrong: Integer;
  Order: string;
begin
  D := TDictionary<Byte, Byte>.Create(5);
  for I := 0 to 199 do
    D.Add(Byte(I), Byte(255 - I));
  for I := 0 to 199 do
    if I mod 4 <> 3 then
      D.Remove(Byte(I));
  for I := 0 to 199 do
    if I mod 4 = 0 then
      D.Add(Byte(I), Byte(I));
  Wrong := 0;
  Order := '';
  for var P in D do
  begin
    if (P.Key mod 4 = 0) and (P.Value <> P.Key) or
        (P.Key mod 4 = 3) and (P.Value <> 255 - P.Key) then
      Inc(Wrong);
    if (P.Key < 12) or (P.Key > 190) then
      Order := Order + ' ' + IntToStr(P.Key);
  end;
  WriteLn('both: ', D.Count, ' wrong ', Wrong, ' order', Order);
  try
    D.Add(4, 9);
  except
    on E: EListError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  D.Clear;
  D.Add(255, 0);
  WriteLn('cleared: ', D.Count, ' ', D[255], ' ', D.ContainsKey(0));
  D.Free;
end;

procedure Near<T>(const Name: string; const Items: TArray<T>);
var
  Keys: TDictionary<T, Integer>;
  Values: TDictionary<Integer, T>;
  I, Right: Integer;
begin
  Keys := TDictionary<T, Integer>.Create;
  Values := TDictionary<Integer, T>.Create;
  for I := 0 to High(Items) do
  begin
    Keys.Add(Items[I], I);
    Values.Add(I, Items[I]);
  end;
  Right := 0;
  for I := 0 to High(Items) do
    if (Keys[Items[I]] = I) and KeyEquals<T>(Values[I], Items[I]) then
      Inc(Right);
  WriteLn(Name, ': ', Right, ' of ', Length(Items));
  Keys.Free;
  Values.Free;
end;

begin
  ByteKeys;
  ByteValues;
  Holes;
  Near<Byte>('Byte', [0, 255, 1, 128, 127]);
  Near<TOctet>('TOctet', [0, 255, 1, 128, 127]);
  Near<TSmall>('TSmall', [0, 200, 1, 128, 127]);
  Near<ShortInt>('ShortInt', [0, -128, 1, -1, 127]);
  Near<Boolean>('Boolean', [True, False]);
  Near<Char>('Char', ['a', 'b', 'z', 'A', '0']);
end.
