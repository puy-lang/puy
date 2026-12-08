program UuidFormat;

// The text and byte forms of TUuid (stdlib/Puy.Uuid/README.md 2, 3): the forms Parse and
// TryParse take (either case, bare or in braces) and refuse (EConvertError), ToString in
// lowercase without braces, ToBytes / FromBytes in RFC 9562's order and their round trip, a
// wrong number of bytes (EArgumentException), the example values of RFC 9562's appendix A with
// their versions and the time of the version 7 one, Nil, Max, and Timestamp of a UUID that is
// not version 7 and of a version 7 one whose time is past the range of TInstant (ERangeError).

uses
  System.SysUtils, Puy.Uuid;

function Hex(const B: TBytes): string;
begin
  Result := '';
  for var X in B do
    Result := Result + IntToHex(X, 2);
end;

procedure TryText(const S: string);
var
  G: TGUID;
begin
  if TUuid.TryParse(S, G) then
    WriteLn('TryParse ''', S, ''': ', TUuid.ToString(G))
  else
    WriteLn('TryParse ''', S, ''': False, Nil=', G = TUuid.&Nil);
  try
    G := TUuid.Parse(S);
    WriteLn('  Parse: ', TUuid.ToString(G));
  except
    on E: EConvertError do
      WriteLn('  Parse: ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  // Accepted forms
  TryText('919108f7-52d1-4320-9bac-f847db4148a8');
  TryText('919108F7-52D1-4320-9BAC-F847DB4148A8');
  TryText('{919108f7-52D1-4320-9bac-F847DB4148A8}');
  // Refused forms
  TryText('');
  TryText('urn:uuid:919108f7-52d1-4320-9bac-f847db4148a8');
  TryText('919108f752d143209bacf847db4148a8');
  TryText(' 919108f7-52d1-4320-9bac-f847db4148a8');
  TryText('919108f7-52d1-4320-9bac-f847db4148a8 ');
  TryText('919108f7-52d1-4320-9bac_f847db4148a8');
  TryText('919108f7-52d1-4320-9bac-f847db4148ag');
  TryText('{919108f7-52d1-4320-9bac-f847db4148a8');
  TryText('(919108f7-52d1-4320-9bac-f847db4148a8)');

  // The example values of RFC 9562 appendix A: versions 4 and 7
  var V4 := TUuid.Parse('919108f7-52d1-4320-9bac-f847db4148a8');
  var V7 := TUuid.Parse('017f22e2-79b0-7cc3-98c4-dc0c0c07398f');
  WriteLn('v4: ', TUuid.ToString(V4), ' version ', TUuid.Version(V4), ' TGUID ', V4.ToString);
  WriteLn('v7: ', TUuid.ToString(V7), ' version ', TUuid.Version(V7), ' time ',
    TUuid.Timestamp(V7).ToString);

  // Bytes in RFC 9562's order and back
  var B := TUuid.ToBytes(V7);
  WriteLn('ToBytes: ', Hex(B));
  WriteLn('ToByteArray: ', Hex(V7.ToByteArray));
  WriteLn('FromBytes: ', TUuid.ToString(TUuid.FromBytes(B)), ' equal ', TUuid.FromBytes(B) = V7);
  var Lengths: TArray<Integer> := [0, 15, 17];
  for var Len in Lengths do
  begin
    SetLength(B, Len);
    try
      TUuid.FromBytes(B);
      WriteLn('FromBytes ', Len, ': no exception');
    except
      on E: EArgumentException do
        WriteLn('FromBytes ', Len, ': ', E.ClassName, ': ', E.Message);
    end;
  end;

  // Nil and Max
  WriteLn('Nil: ', TUuid.ToString(TUuid.&Nil), ' version ', TUuid.Version(TUuid.&Nil),
    ' Empty ', TUuid.&Nil = TGUID.Empty);
  WriteLn('Max: ', TUuid.ToString(TUuid.Max), ' version ', TUuid.Version(TUuid.Max));
  WriteLn('Max bytes: ', Hex(TUuid.ToBytes(TUuid.Max)));
  WriteLn('Parse Max: ', TUuid.Parse('FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF') = TUuid.Max);

  // Timestamp of other versions
  var Others: TArray<TGUID> := [V4, TUuid.&Nil, TUuid.Max];
  for var G in Others do
    try
      TUuid.Timestamp(G);
      WriteLn('Timestamp: no exception');
    except
      on E: EArgumentException do
        WriteLn('Timestamp ', TUuid.ToString(G), ': ', E.ClassName, ': ', E.Message);
    end;
  try
    TUuid.Timestamp(TUuid.Parse('ffffffff-ffff-7fff-bfff-ffffffffffff'));
    WriteLn('Timestamp past TInstant: no exception');
  except
    on E: ERangeError do
      WriteLn('Timestamp past TInstant: ', E.ClassName, ': ', E.Message);
  end;
end.
