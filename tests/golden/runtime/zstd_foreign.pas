program ZstdForeign;

// Frames written by the zstd command (v1.5.5) decompress, with and without a formatted
// dictionary; dictionaries of both kinds round-trip, and a frame refuses a dictionary whose ID
// is not the one it names.
uses
  System.SysUtils, Puy.Zstd;

procedure Report(const Data: TBytes; Dictionary: TZstdDictionary);
begin
  try
    WriteLn(ZstdDecompressStr(Data, ZstdDefaultMaxOutputSize, Dictionary));
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  // printf 'hello, zstd' | zstd -19 -c
  var Hello: TBytes := [
    $28, $B5, $2F, $FD, $04, $68, $59, $00, $00, $68, $65, $6C, $6C, $6F,
    $2C, $20, $7A, $73, $74, $64, $78, $96, $21, $3C
  ];
  // python3 -c "import sys; sys.stdout.write('abcde' * 10000)" | zstd -19 -c
  var Repeated: TBytes := [
    $28, $B5, $2F, $FD, $04, $68, $6D, $00, $00, $28, $61, $62, $63, $64,
    $65, $01, $00, $48, $43, $E8, $45, $0B, $6C, $71, $F4, $79
  ];
  // 200 samples, sample N being the line
  //   {"id": N, "name": "userN", "role": "member", "active": true}
  // then: zstd --train samples/* -o dict --maxdict=256 --dictID=12345
  var Formatted: TBytes := [
    $37, $A4, $30, $EC, $39, $30, $00, $00, $19, $10, $10, $3C, $A5, $03,
    $00, $00, $E6, $79, $9E, $E7, $1E, $47, $B4, $1B, $0A, $91, $5B, $EE,
    $2D, $F7, $FC, $AC, $8A, $06, $C3, $04, $00, $00, $00, $20, $73, $0D,
    $00, $00, $00, $04, $00, $00, $00, $00, $37, $5C, $0C, $00, $00, $00,
    $00, $00, $21, $4A, $15, $00, $00, $00, $00, $00, $00, $00, $00, $17,
    $00, $00, $00, $18, $4C, $03, $00, $00, $00, $00, $00, $00, $00, $00,
    $F4, $6E, $8A, $9B, $00, $00, $00, $00, $00, $00, $00, $00, $00, $00,
    $00, $00, $00, $00, $00, $01, $00, $00, $00, $04, $00, $00, $00, $08,
    $00, $00, $00, $20, $22, $61, $63, $74, $69, $76, $65, $22, $3A, $20,
    $74, $72, $75, $65, $7D, $0A, $7B, $22, $69, $64, $22, $3A, $20, $39,
    $35, $2C, $20, $22, $6E, $61, $6D, $65, $22, $3A, $20, $22, $75, $73,
    $65, $72, $39, $35, $22, $2C, $20, $22, $72, $6F, $6C, $61, $63, $74,
    $69, $76, $65, $22, $3A, $20, $74, $72, $75, $65, $7D, $0A, $7B, $22,
    $69, $64, $22, $3A, $20, $31, $34, $33, $2C, $20, $22, $6E, $61, $6D,
    $65, $22, $3A, $20, $22, $75, $73, $65, $72, $31, $34, $33, $22, $2C,
    $20, $22, $72, $6F, $6C, $61, $63, $74, $69, $76, $65, $22, $3A, $20,
    $74, $72, $75, $65, $7D, $0A, $7B, $22, $69, $64, $22, $3A, $20, $31,
    $37, $39, $2C, $20, $22, $6E, $61, $6D, $65, $22, $3A, $20, $22, $75,
    $73, $65, $72, $31
  ];
  // printf '{"id": 7, "name": "user7", "role": "member", "active": true}' |
  //   zstd -19 -D dict -c
  var WithDictionary: TBytes := [
    $28, $B5, $2F, $FD, $26, $39, $30, $3C, $DD, $00, $00, $48, $7B, $37,
    $37, $6D, $65, $6D, $62, $65, $72, $06, $C0, $3C, $D3, $01, $A8, $09,
    $D1, $5C, $17, $9C, $65, $67, $A7, $87, $59, $3D, $71, $21, $94, $B3
  ];

  WriteLn(ZstdDecompressStr(Hello));
  var Text := ZstdDecompressStr(Repeated);
  var Expected := '';
  for var I := 1 to 10000 do
    Expected := Expected + 'abcde';
  WriteLn('repeated: ', Length(Text), ' ', Text = Expected);

  // Frames one after another decompress in order; a skippable frame is passed over
  var Skippable: TBytes := [$50, $2A, $4D, $18, $03, $00, $00, $00, $01, $02, $03];
  WriteLn(ZstdDecompressStr(Hello + Skippable + ZstdCompressStr(' and more')));

  var Dictionary := TZstdDictionary.Create(Formatted);
  WriteLn('formatted ID: ', Dictionary.Id);
  Report(WithDictionary, Dictionary);
  WriteLn(ZstdDecompressStr(ZstdCompressStr('{"id": 42, "name": "user42"}', Dictionary),
    ZstdDefaultMaxOutputSize, Dictionary));

  var Raw := TZstdDictionary.Create(TEncoding.UTF8.GetBytes('the content of a raw dictionary'));
  WriteLn('raw ID: ', Raw.Id);
  var Small := ZstdCompressStr('the content of a raw dictionary, again', Raw);
  var Plain := ZstdCompressStr('the content of a raw dictionary, again');
  WriteLn('raw shrinks: ', Length(Small) < Length(Plain));
  WriteLn(ZstdDecompressStr(Small, ZstdDefaultMaxOutputSize, Raw));

  // The frame names the dictionary 12345: no dictionary, or a raw one, is refused
  Report(WithDictionary, nil);
  Report(WithDictionary, Raw);
  var Other: TBytes := Copy(Formatted);
  Other[4] := $3A;
  Report(WithDictionary, TZstdDictionary.Create(Other));
end.
