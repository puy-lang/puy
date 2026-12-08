program DumpSupportsGuid;

// The dumps of Supports asking with a TGUID (objects.md 7.6, 15.4): `supports-guid` with the
// interface of the `out` variable, or IInterface without one, and `supports-class-guid`; the GUID
// is the operand after `X`, here the constant the name of an interface converts to. The code is
// `SupportsGuid` on X held in a temporary, the class-reference flag, the GUID and the interface's
// type index.

uses System.SysUtils;

type
  IShape = interface
    ['{0F8FAD5B-D9CB-469F-A165-70867728950E}']
    function Area: Integer;
  end;

  TSquare = class(TRefObject, IShape)
  public
    function Area: Integer;
  end;

function TSquare.Area: Integer;
begin
  Result := 4;
end;

var
  O: TObject;
  S: IShape;
  G: TGUID;
begin
  O := TSquare.Create;
  G := IShape;
  WriteLn(Supports(O, G));
  if Supports(O, G, S) then
    WriteLn(S.Area);
  WriteLn(Supports(TSquare, G));
end.
