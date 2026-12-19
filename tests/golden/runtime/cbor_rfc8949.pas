program CborRfc8949;

// Read the wire forms from RFC 8949 Appendix A that this unit supports.
uses
  Puy.Cbor,
  System.Math,
  System.Rtti,
  System.SysUtils;

type
  TPair = record
    a: Integer;
    b: TArray<Integer>;
  end;
  TEmpty = record
  end;
  TWords = record
    a, b, c, d, e: string;
  end;
  TAmounts = record
    Fun: Boolean;
    Amt: Integer;
  end;

procedure Check<T>(const Data: TBytes);
begin
  WriteLn(TValue.From<T>(TCbor.Deserialize<T>(Data)).ToString);
end;

procedure ShowBytes(const Data: TBytes);
begin
  for var B in Data do
    Write(IntToHex(B, 2));
  WriteLn;
end;

begin
  Check<UInt64>([$00]);
  Check<UInt64>([$01]);
  Check<UInt64>([$0A]);
  Check<UInt64>([$17]);
  Check<UInt64>([$18, $18]);
  Check<UInt64>([$18, $19]);
  Check<UInt64>([$18, $64]);
  Check<UInt64>([$19, $03, $E8]);
  Check<UInt64>([$1A, $00, $0F, $42, $40]);
  Check<UInt64>([$1B, $00, $00, $00, $E8, $D4, $A5, $10, $00]);
  Check<UInt64>([$1B, $FF, $FF, $FF, $FF, $FF, $FF, $FF, $FF]);
  Check<Int64>([$20]);
  Check<Int64>([$29]);
  Check<Int64>([$38, $63]);
  Check<Int64>([$39, $03, $E7]);
  Check<Double>([$3B, $FF, $FF, $FF, $FF, $FF, $FF, $FF, $FF]);

  Check<Double>([$F9, $00, $00]);
  WriteLn(Double(TCbor.Deserialize<Double>([$F9, $80, $00])).ToBits.ToHexString);
  Check<Double>([$F9, $3C, $00]);
  Check<Single>([$F9, $3E, $00]);
  Check<Double>([$FB, $3F, $F1, $99, $99, $99, $99, $99, $9A]);
  Check<Double>([$F9, $7B, $FF]);
  Check<Double>([$FA, $47, $C3, $50, $00]);
  Check<Double>([$FA, $7F, $7F, $FF, $FF]);
  Check<Double>([$FB, $7E, $37, $E4, $3C, $88, $00, $75, $9C]);
  Check<Double>([$F9, $00, $01]);
  Check<Double>([$F9, $04, $00]);
  Check<Double>([$F9, $C4, $00]);
  Check<Double>([$FB, $C0, $10, $66, $66, $66, $66, $66, $66]);
  WriteLn(IsInfinite(TCbor.Deserialize<Double>([$F9, $7C, $00])));
  WriteLn(IsNan(TCbor.Deserialize<Double>([$F9, $7E, $00])));
  WriteLn(TCbor.Deserialize<Double>([$F9, $FC, $00]) = NegInfinity);
  WriteLn(IsInfinite(TCbor.Deserialize<Double>([$FA, $7F, $80, $00, $00])));
  WriteLn(IsNan(TCbor.Deserialize<Double>([$FA, $7F, $C0, $00, $00])));
  WriteLn(TCbor.Deserialize<Double>([$FA, $FF, $80, $00, $00]) = NegInfinity);
  WriteLn(IsInfinite(TCbor.Deserialize<Double>([$FB, $7F, $F0, 0, 0, 0, 0, 0, 0])));
  WriteLn(IsNan(TCbor.Deserialize<Double>([$FB, $7F, $F8, 0, 0, 0, 0, 0, 0])));
  WriteLn(TCbor.Deserialize<Double>([$FB, $FF, $F0, 0, 0, 0, 0, 0, 0]) = NegInfinity);

  Check<Boolean>([$F4]);
  Check<Boolean>([$F5]);
  WriteLn(TCbor.Deserialize<Nullable<Integer>>([$F6]).HasValue);
  ShowBytes(TCbor.Deserialize<TBytes>([$40]));
  ShowBytes(TCbor.Deserialize<TBytes>([$44, $01, $02, $03, $04]));
  ShowBytes(TCbor.Deserialize<TBytes>([$5F, $42, $01, $02, $43, $03, $04, $05, $FF]));
  Check<string>([$60]);
  Check<string>([$61, $61]);
  Check<string>([$64, $49, $45, $54, $46]);
  Check<string>([$62, $22, $5C]);
  Check<string>([$62, $C3, $BC]);
  Check<string>([$63, $E6, $B0, $B4]);
  Check<string>([$64, $F0, $90, $85, $91]);
  Check<string>([$7F, $65, $73, $74, $72, $65, $61, $64, $6D, $69, $6E, $67, $FF]);
  WriteLn(IntToHex(Ord(TCbor.Deserialize<string>([$63, $EF, $BB, $BF])[1]), 4));

  WriteLn(Length(TCbor.Deserialize<TArray<Integer>>([$80])));
  for var I in TCbor.Deserialize<TArray<Integer>>([$83, $01, $02, $03]) do
    WriteLn(I);
  WriteLn(Length(TCbor.Deserialize<TArray<Integer>>([$9F, $FF])));
  var Nested := TCbor.Deserialize<TArray<TArray<Integer>>>(
    [$9F, $82, $02, $03, $9F, $04, $05, $FF, $FF]
  );
  WriteLn(Length(Nested), ' ', Nested[0][1], ' ', Nested[1][1]);
  TCbor.Deserialize<TEmpty>([$A0]);
  var P := TCbor.Deserialize<TPair>([$A2, $61, $61, $01, $61, $62, $82, $02, $03]);
  WriteLn(P.a, ' ', Length(P.b), ' ', P.b[0], ' ', P.b[1]);
  P := TCbor.Deserialize<TPair>([$BF, $61, $61, $01, $61, $62, $9F, $02, $03, $FF, $FF]);
  WriteLn(P.a, ' ', Length(P.b), ' ', P.b[0], ' ', P.b[1]);
  var W := TCbor.Deserialize<TWords>(
    [
      $A5,
      $61,
      $61,
      $61,
      $41,
      $61,
      $62,
      $61,
      $42,
      $61,
      $63,
      $61,
      $43,
      $61,
      $64,
      $61,
      $44,
      $61,
      $65,
      $61,
      $45
    ]
  );
  WriteLn(W.a, W.b, W.c, W.d, W.e);
  var A := TCbor.Deserialize<TAmounts>(
    [$BF, $63, $46, $75, $6E, $F5, $63, $41, $6D, $74, $21, $FF]
  );
  WriteLn(A.Fun, ' ', A.Amt);
  var Fixed := TCbor.Deserialize<TArray<Integer>>(
    [
      $98,
      $19,
      1,
      2,
      3,
      4,
      5,
      6,
      7,
      8,
      9,
      10,
      11,
      12,
      13,
      14,
      15,
      16,
      17,
      18,
      19,
      20,
      21,
      22,
      23,
      $18,
      24,
      $18,
      25
    ]
  );
  var Chunked := TCbor.Deserialize<TArray<Integer>>(
    [
      $9F,
      1,
      2,
      3,
      4,
      5,
      6,
      7,
      8,
      9,
      10,
      11,
      12,
      13,
      14,
      15,
      16,
      17,
      18,
      19,
      20,
      21,
      22,
      23,
      $18,
      24,
      $18,
      25,
      $FF
    ]
  );
  WriteLn(Length(Fixed), ' ', Length(Chunked));
  for var I := 0 to High(Fixed) do
  begin
    Assert(Fixed[I] = I + 1);
    Assert(Chunked[I] = I + 1);
  end;

  // Longer argument encodings are valid for numbers and lengths.
  Check<UInt64>([$1B, 0, 0, 0, 0, 0, 0, 0, 1]);
  Check<Int64>([$38, 0]);
  Check<string>([$78, 1, $61]);
end.
