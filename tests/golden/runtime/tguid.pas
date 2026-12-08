// puy-test: random=1234567890123
program TGuidValues;

// TGUID and the GUID routines of System.SysUtils (stdlib/System/TGUID.md): Create from the text
// in braces (either case) and from 16 bytes (D1 to D3 little or big endian), the texts Create
// refuses (EConvertError) and a wrong number of bytes (EArgumentException), ToString,
// ToByteArray, Empty, `=` / `<>`, TryParse, a TGUID as a dictionary key, the version and variant
// bits of NewGuid and CreateGUID (over a source of random numbers that repeats one value, so the
// value is known), GUIDToString, StringToGUID and IsEqualGUID, and the values the
// compiler makes: a string constant and the name of an interface.

uses
  System.SysUtils, System.Generics.Collections;

type
  IFoo = interface
    ['{0F8FAD5B-D9CB-469F-A165-70867728950E}']
  end;

const
  SID_IBar = '{7C9E6679-7425-40DE-944B-E07FC1F90AE7}';
  IID_IBar: TGUID = SID_IBar;

procedure Show(const Title: string; const G: TGUID);
begin
  WriteLn(Title, ': ', G.ToString, ' D1=', IntToHex(G.D1, 8), ' D2=', IntToHex(G.D2, 4), ' D3=',
    IntToHex(G.D3, 4), ' D4[0]=', IntToHex(G.D4[0], 2), ' D4[7]=', IntToHex(G.D4[7], 2));
end;

function Hex(const B: TArray<Byte>): string;
begin
  Result := '';
  for var X in B do
    Result := Result + IntToHex(X, 2);
end;

procedure Texts;
begin
  Show('upper', TGUID.Create('{6F9619FF-8B86-D011-B42D-00C04FC964FF}'));
  Show('lower', TGUID.Create('{6f9619ff-8b86-d011-b42d-00c04fc964ff}'));
  var Bad: TArray<string> := ['6F9619FF-8B86-D011-B42D-00C04FC964FF',
    '{6F9619FF-8B86-D011-B42D-00C04FC964F}', '{6F9619FF-8B86-D011-B42D-00C04FC964FFF}',
    '{6F9619FF-8B86-D011-B42D00C04FC964FFF}', '{6F9619FG-8B86-D011-B42D-00C04FC964FF}',
    '(6F9619FF-8B86-D011-B42D-00C04FC964FF)', ' {6F9619FF-8B86-D011-B42D-00C04FC964FF}', ''];
  for var S in Bad do
  begin
    try
      TGUID.Create(S);
      WriteLn('  accepted ', S);
    except
      on E: EConvertError do
        WriteLn('  ', E.Message);
    end;
    var G: TGUID;
    WriteLn('  TryParse: ', TGUID.TryParse(S, G), ' ', G = TGUID.Empty);
  end;
  // Even a bad final digit must leave the entire output empty.
  var G := TGUID.Create('{919108F7-52D1-4320-9BAC-F847DB4148A8}');
  WriteLn('  TryParse with a bad final digit: ',
    TGUID.TryParse('{919108F7-52D1-4320-9BAC-F847DB4148AG}', G));
  WriteLn('  Value: ', G.ToString);
end;

procedure Bytes;
begin
  var G := TGUID.Create('{00112233-4455-6677-8899-AABBCCDDEEFF}');
  var B := G.ToByteArray;
  WriteLn('ToByteArray: ', Hex(B), ' (', Length(B), ')');
  Show('little', TGUID.Create(B));
  Show('little (False)', TGUID.Create(B, False));
  Show('big', TGUID.Create(B, True));
  WriteLn('round trip: ', TGUID.Create(B) = G);
  var Counts: TArray<Integer> := [0, 15, 17];
  for var N in Counts do
    try
      var Short: TArray<Byte>;
      SetLength(Short, N);
      TGUID.Create(Short);
    except
      on E: EArgumentException do
        WriteLn('  ', E.Message);
    end;
end;

procedure Compare;
begin
  var A := TGUID.Create('{00112233-4455-6677-8899-AABBCCDDEEFF}');
  var B := A;
  B.D4[7] := 0;
  WriteLn('A = A: ', A = A, ', A = B: ', A = B, ', A <> B: ', A <> B, ', B = B: ', B = B);
  Show('Empty', TGUID.Empty);
  WriteLn('Default = Empty: ', Default(TGUID) = TGUID.Empty);
  var D := TDictionary<TGUID, string>.Create;
  try
    D.Add(A, 'a');
    D.Add(B, 'b');
    D.AddOrSetValue(TGUID.Create('{00112233-4455-6677-8899-aabbccddeeff}'), 'a2');
    WriteLn('dictionary: ', D.Count, ' ', D[A], ' ', D[B]);
  finally
    D.Free;
  end;
end;

procedure Random;
begin
  var A := TGUID.NewGuid;
  var B := TGUID.NewGuid;
  var C: TGUID;
  WriteLn('CreateGUID: ', CreateGUID(C));
  var All: TArray<TGUID> := [A, B, C];
  for var G in All do
    WriteLn(G.ToString, ' version ', G.D3 shr 12, ', variant ', G.D4[0] shr 6);
end;

procedure Routines;
begin
  var G := StringToGUID('{0f8fad5b-d9cb-469f-a165-70867728950e}');
  WriteLn('GUIDToString: ', GUIDToString(G));
  WriteLn('IsEqualGUID: ', IsEqualGUID(G, TGUID.Create(GUIDToString(G))), ' ',
    IsEqualGUID(G, TGUID.Empty));
  try
    StringToGUID('0f8fad5b-d9cb-469f-a165-70867728950e');
  except
    on E: EConvertError do
      WriteLn('StringToGUID: ', E.Message);
  end;
end;

procedure CompilerValues;
begin
  Show('const', IID_IBar);
  Show('literal', '{6F9619FF-8B86-D011-B42D-00C04FC964FF}');
  Show('interface', IFoo);
  var G: TGUID := IFoo;
  WriteLn('G = IFoo: ', G = IFoo, ', IsEqualGUID(IFoo, IID_IBar): ', IsEqualGUID(IFoo, IID_IBar));
end;

begin
  Texts;
  Bytes;
  Compare;
  Random;
  Routines;
  CompilerValues;
end.
