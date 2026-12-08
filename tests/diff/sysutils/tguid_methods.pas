program TGuidMethods;

// The members of TGUID (stdlib/System/TGUID.md): Create from the text in braces and from 16
// bytes (D1 to D3 little endian), ToString, ToByteArray, Empty, and `=` / `<>`.

uses System.SysUtils;

function Hex(const B: TBytes): string;
var
  I: Integer;
begin
  Result := '';
  for I := 0 to Length(B) - 1 do
    Result := Result + IntToHex(B[I], 2);
end;

var
  G, H: TGUID;
  B: TBytes;
begin
  G := TGUID.Create('{00112233-4455-6677-8899-AABBCCDDEEFF}');
  WriteLn(G.ToString);
  B := G.ToByteArray;
  WriteLn(Hex(B), ' ', Length(B));
  H := TGUID.Create(B);
  WriteLn(H.ToString, ' ', G = H, ' ', G <> H);
  H.D1 := 0;
  WriteLn(G = H, ' ', G <> H);
  WriteLn(TGUID.Empty.ToString, ' ', TGUID.Empty = H);
end.
