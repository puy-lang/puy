program CborErrors;

// Malformed input must fail even when a conversion would discard the offending value.
uses
  Puy.Cbor,
  Puy.Serialization,
  System.SysUtils;

type
  TOnlyA = record
    a: Integer;
  end;

procedure Reject<T>(const LabelText: string; const Bytes: TBytes);
begin
  try
    TCbor.Deserialize<T>(Bytes);
    WriteLn(LabelText, ': accepted');
  except
    on E: ESerializationError do
      WriteLn(LabelText, ': ', E.Errors[0].Kind, ' ', E.Message);
  end;
end;

function Nested(Depth: Integer): TBytes;
begin
  // An ignored member holds the nested array, exercising validation outside the typed shape.
  SetLength(Result, Depth + 4);
  Result[0] := $A1;
  Result[1] := $61;
  Result[2] := $78;
  for var I := 3 to Depth + 2 do
    Result[I] := $81;
  Result[Depth + 3] := 0;
end;

begin
  Reject<Integer>('empty', []);
  Reject<UInt64>('short integer', [$1B, 0, 0, 0]);
  Reject<Double>('short float', [$FA, 0, 0]);
  Reject<Integer>('reserved 28', [$1C]);
  Reject<Integer>('reserved 29', [$1D]);
  Reject<Integer>('reserved 30', [$1E]);
  Reject<Integer>('indefinite integer', [$1F]);
  Reject<Integer>('indefinite tag', [$DF, $00]);
  Reject<Integer>('break', [$FF]);
  Reject<Integer>('tagged integer', [$C0, $00]);
  Reject<Integer>('unknown tag', [$D9, $01, $00, $00]);
  Reject<Boolean>('undefined', [$F7]);
  Reject<Boolean>('unknown simple', [$F8, $FF]);
  Reject<Boolean>('invalid two-byte simple', [$F8, $14]);
  Reject<Integer>('extra item', [$00, $00]);
  Reject<string>('invalid UTF-8', [$62, $C0, $AF]);
  Reject<string>('chunk splits code point', [$7F, $61, $C2, $61, $A2, $FF]);
  Reject<string>('nested indefinite text', [$7F, $7F, $FF, $FF]);
  Reject<TBytes>('mixed string chunks', [$5F, $60, $FF]);
  Reject<TBytes>('unterminated bytes', [$5F, $40]);
  Reject<TBytes>('oversized bytes', [$5B, $FF, $FF, $FF, $FF, $FF, $FF, $FF, $FF]);
  Reject<string>('oversized text', [$7A, $FF, $FF, $FF, $FF]);
  Reject<TArray<Integer>>('oversized array', [$9A, $FF, $FF, $FF, $FF]);
  Reject<TOnlyA>('oversized map', [$BA, $FF, $FF, $FF, $FF]);
  Reject<TOnlyA>('short map', [$A1, $61, $61]);
  Reject<TOnlyA>('leftover map key', [$BF, $61, $61, $FF]);
  Reject<TOnlyA>('nontext map key', [$A1, 0, 1]);
  Reject<TOnlyA>('duplicate map key', [$A2, $61, $61, 1, $61, $61, 2]);
  Reject<TOnlyA>('duplicate in skipped map', [$A1, $61, $78, $A2, $61, $61, 1, $61, $61, 2]);
  Reject<TOnlyA>('invalid skipped value', [$A1, $61, $78, $C0, 0]);
  Reject<TOnlyA>('typed error', [$A1, $61, $61, $41, $00]);
  Reject<Int64>('below Int64', [$3B, $80, 0, 0, 0, 0, 0, 0, 0]);
  Reject<Int64>('above Int64', [$1B, $80, 0, 0, 0, 0, 0, 0, 0]);
  Reject<UInt64>('negative UInt64', [$20]);
  Reject<Single>('above Single', [$FB, $7F, $EF, $FF, $FF, $FF, $FF, $FF, $FF]);

  var Options := TSerialOptions.Default;
  Options.DuplicateKeys := TSerialDuplicateKeys.sdLastWins;
  var A := TCbor.Deserialize<TOnlyA>([$A2, $61, $61, $F4, $7F, $61, $61, $FF, 7], Options);
  WriteLn('duplicate last wins: ', A.a);

  A := TCbor.Deserialize<TOnlyA>(Nested(511));
  WriteLn('depth 512: ', A.a);
  try
    TCbor.Deserialize<TOnlyA>(Nested(512));
    WriteLn('depth 513: accepted');
  except
    on E: ESerializationError do
      WriteLn(
        'depth 513: ',
        E.Errors[0].Kind,
        ' ',
        E.Errors[0].Message,
        ' path length ',
        Length(E.Errors[0].Path)
      );
  end;
  Options.MaxDepth := 1;
  try
    TCbor.Deserialize<TOnlyA>(Nested(1), Options);
  except
    on E: ESerializationError do
      WriteLn('custom depth: ', E.Message);
  end;
end.
