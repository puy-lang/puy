program CborCurrency;

// Check the exact decimal wire form, wider accepted inputs, and contextual tag handling.
uses
  Puy.Cbor,
  Puy.Serialization,
  System.Rtti,
  System.SysUtils;

type
  TDoubleField = record
    Value: Double;
  end;

  TAmount = class
  public
    Value: Currency;
  end;

function Decimal(V: Currency): string;
begin
  Result := TValue.From<Currency>(V).ToString;
end;

procedure RoundTrip(V: Currency);
begin
  var Encoded := TCbor.Serialize<Currency>(V);
  Write(Decimal(V), ' ');
  for var B in Encoded do
    Write(IntToHex(B, 2));
  WriteLn(' ', TCbor.Deserialize<Currency>(Encoded) = V);
end;

procedure Read(const Encoded: TBytes);
begin
  WriteLn(Decimal(TCbor.Deserialize<Currency>(Encoded)));
end;

procedure Reject<T>(const Name: string; const Encoded: TBytes);
begin
  try
    TCbor.Deserialize<T>(Encoded);
    WriteLn(Name, ': accepted');
  except
    on E: ESerializationError do
      WriteLn(Name, ': ', E.Errors[0].Kind, ' ', E.Message);
  end;
end;

begin
  RoundTrip(2);
  RoundTrip(-3);
  RoundTrip(1.5);
  RoundTrip(0.0001);
  RoundTrip(-2.25);
  RoundTrip(StrToCurr('922337203685477.5807'));
  var Minimum := StrToCurr('-922337203685477.5808');
  RoundTrip(Minimum);

  Read([$C4, $82, $23, $19, $3A, $98]); // [-4, 15000]
  Read([$C4, $82, $02, $03]); // [2, 3]
  Read([$FB, $3F, $B9, $99, $99, $99, $99, $99, $9A]); // binary64 0.1
  Read([$F9, $3E, $00]); // binary16 1.5
  Read([$FA, $BF, $A0, $00, $00]); // binary32 -1.25
  Read([$D8, $04, $9F, $38, $04, $19, $00, $0A, $FF]); // [-5, 10]
  Read([$C4, $82, $1B, $FF, $FF, $FF, $FF, $FF, $FF, $FF, $FF, $00]); // 0 × 10^huge
  Read([$C4, $82, $24, $1B, $8A, $C7, $23, $04, $89, $E8, $00, $00]); // [-5, 10^19]

  Reject<Currency>('fifth decimal place', [$C4, $82, $24, $19, $30, $39]);
  Reject<Currency>('integer range', [$1B, $00, $03, $46, $DC, $5D, $63, $88, $66]);
  Reject<Currency>('decimal range', [$C4, $82, $23, $1B, $80, $00, $00, $00, $00, $00, $00, $00]);
  Reject<Currency>('huge exponent', [$C4, $82, $1B, $FF, $FF, $FF, $FF, $FF, $FF, $FF, $FF, $01]);
  Reject<Currency>(
    'huge negative exponent',
    [$C4, $82, $3B, $FF, $FF, $FF, $FF, $FF, $FF, $FF, $FF, $01]
  );
  Reject<Currency>('double precision', [$FB, $3F, $BF, $9A, $6B, $50, $B0, $F2, $7C]); // 0.12345
  Reject<Currency>('NaN', [$F9, $7E, $00]);
  Reject<Currency>('text', [$63, $31, $2E, $35]);
  Reject<Currency>('bignum', [$C4, $82, $20, $C2, $41, $0F]);
  Reject<Currency>('wrong length', [$C4, $81, $20]);
  Reject<Currency>('wrong element type', [$C4, $82, $20, $60]);
  Reject<TDoubleField>('double field', [$A1, $65, $56, $61, $6C, $75, $65, $C4, $82, $20, $0F]);

  var R := TCbor.Deserialize<TDoubleField>([$A1, $61, $78, $C4, $82, $20, $0F]);
  WriteLn('skipped tag 4: ', R.Value = 0);

  var A := TAmount.Create;
  A.Value := Minimum;
  var CopyOfA := TAmount(TCbor.DeserializeObject(TCbor.SerializeObject(A), TAmount));
  WriteLn('RTTI: ', A.Value = CopyOfA.Value);
  CopyOfA.Free;
  A.Free;
end.
