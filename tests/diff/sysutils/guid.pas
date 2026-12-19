// puy-test: random=1234567890123, skip-web
program Guid;

// TGUID and the GUID routines of System.SysUtils (stdlib/System/TGUID.md): the fields,
// GUIDToString, StringToGUID (either case), IsEqualGUID, a typed constant written as a string, the
// name of an interface as a TGUID, Supports asking with a TGUID, and the version and variant bits
// of CreateGUID. FPC does not take a string constant for a TGUID argument (golden/runtime/tguid).

uses System.SysUtils;

type
  IFoo = interface
    ['{0F8FAD5B-D9CB-469F-A165-70867728950E}']
    function Name: string;
  end;

  IBar = interface
    ['{7C9E6679-7425-40DE-944B-E07FC1F90AE7}']
  end;

  TFoo = class(TInterfacedObject, IFoo)
  public
    function Name: string;
  end;

const
  IID_IBar: TGUID = '{7C9E6679-7425-40DE-944B-E07FC1F90AE7}';

function TFoo.Name: string;
begin
  Result := 'foo';
end;

procedure Show(const Title: string; const G: TGUID);
begin
  WriteLn(Title, ': ', GUIDToString(G), ' ', IntToHex(G.D1, 8), ' ', IntToHex(G.D2, 4), ' ',
    IntToHex(G.D3, 4), ' ', IntToHex(G.D4[0], 2), ' ', IntToHex(G.D4[7], 2));
end;

var
  G, H: TGUID;
  X: IInterface;
  F: IFoo;
  N: Integer;
begin
  G := StringToGUID('{6f9619ff-8b86-d011-b42d-00c04fc964ff}');
  Show('StringToGUID', G);
  H := G;
  WriteLn('IsEqualGUID: ', IsEqualGUID(G, H));
  H.D4[7] := 0;
  WriteLn('IsEqualGUID: ', IsEqualGUID(G, H));
  Show('typed constant', IID_IBar);
  Show('interface', IFoo);
  G := IFoo;
  WriteLn('IsEqualGUID: ', IsEqualGUID(G, IFoo), ' ', IsEqualGUID(G, IID_IBar));
  X := TFoo.Create;
  WriteLn('Supports: ', Supports(X, G), ' ', Supports(X, IID_IBar));
  F := nil;
  if Supports(X, G, F) then
    WriteLn('Name: ', F.Name);
  try
    StringToGUID('6f9619ff-8b86-d011-b42d-00c04fc964ff');
    WriteLn('no exception');
  except
    on E: EConvertError do
      WriteLn('EConvertError');
  end;
  N := CreateGUID(G);
  WriteLn('CreateGUID: ', N, ' version ', G.D3 shr 12, ' variant ', G.D4[0] shr 6);
end.
