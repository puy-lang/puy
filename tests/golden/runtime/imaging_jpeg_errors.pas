program ImagingJpegErrors;

// Broken JPEGs, the kinds that are not supported and the limits of reading
// (docs/spec/stdlib/Puy.Imaging/JpegRead.md 2, Files.md 1). The files are put together here from
// segments, around a gray image of one block that takes two bits.

uses
  Puy.Imaging,
  System.SysUtils;

function Join(const A, B: TBytes): TBytes;
begin
  Result := Copy(A);
  SetLength(Result, Length(A) + Length(B));
  for var I := 0 to High(B) do
    Result[Length(A) + I] := B[I];
end;

function Segment(Marker: Byte; const Data: TBytes): TBytes;
begin
  var Size := Length(Data) + 2;
  Result := Join([$FF, Marker, Size shr 8, Size and 255], Data);
end;

// Between the markers of the start and of the end
function Jpeg(const Parts: TArray<TBytes>): TBytes;
begin
  Result := [$FF, $D8];
  for var P in Parts do
    Result := Join(Result, P);
  Result := Join(Result, [$FF, $D9]);
end;

// Marker is the process; every component has the table 0 of the steps
function Frame(
  Marker, Bits: Byte;
  Width, Height: Integer;
  const Factors: TBytes
): TBytes;
begin
  var Data: TBytes := [
    Bits,
    Height shr 8,
    Height and 255,
    Width shr 8,
    Width and 255,
    Length(Factors)
  ];
  for var I := 0 to High(Factors) do
    Data := Join(Data, [I + 1, Factors[I], 0]);
  Result := Segment(Marker, Data);
end;

// The scan of the component Id with the tables 0
function Scan(Id, First, Last, Approximation: Byte; const Data: TBytes): TBytes;
begin
  Result := Join(Segment($DA, [1, Id, 0, First, Last, Approximation]), Data);
end;

// The class and the number of the table, and the only code of each length from 1 on
function Codes(Head: Byte; const Values: TBytes): TBytes;
begin
  var Data: TBytes := [Head];
  for var I := 0 to 15 do
    Data := Join(Data, [Ord(I < Length(Values))]);
  Result := Segment($C4, Join(Data, Values));
end;

procedure Check(const Name: string; const Data: TBytes); overload;
begin
  try
    var Img := TPixelImage.Decode(Data);
    WriteLn(Name, ': ', Img.Width, ' x ', Img.Height, ', ', Img.Colors[0, 0].R);
  except
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

// The kinds that cannot be read have a size all the same
procedure CheckKind(const Name: string; const Data: TBytes);
begin
  var Info := TPixelImage.ReadInfo(Data);
  Check(Name + ' of ' + IntToStr(Info.Width) + ' x ' + IntToStr(Info.Height), Data);
end;

begin
  var Steps := Segment($DB, Join([0], TEncoding.ASCII.GetBytes(StringOfChar(#8, 64))));
  var Head := Frame($C0, 8, 8, 8, [$11]);
  // 0: the same as the last block; 10: a difference of 4 bits
  var Dc := Codes($00, [0, 4]);
  // 0: the end of the block; 10: 16 zeros; 110: a coefficient of 1 bit after a zero
  var Ac := Codes($10, [$00, $F0, $11]);
  var Tables := Join(Join(Steps, Dc), Ac);
  var Data := Scan(1, 0, 63, 0, [$3F]);
  var Good := Jpeg([Tables, Head, Data]);
  Check('good', Good);
  Check('brighter', Jpeg([Tables, Head, Scan(1, 0, 63, 0, [%10111101])]));
  Check('after the end', Join(Good, [1, 2, 3]));
  Check('between the segments', Jpeg([Tables, [1, 2, $FF, $FF], Head, [$FF, $D0, 0], Data, [7]]));
  Check('comment', Jpeg([Tables, Segment($FE, [1, 2]), Head, Data]));

  // A step of 256 in 2 bytes, and a difference of 1: an eighth of the product is added to 128
  var Wide: TBytes := [$10];
  for var I := 1 to 64 do
    Wide := Join(Wide, [1, 0]);
  Check(
    'extended, wide steps',
    Jpeg(
      [
        Segment($DB, Wide),
        Codes($00, [0, 1]),
        Ac,
        Frame($C1, 8, 8, 8, [$11]),
        Scan(1, 0, 63, 0, [%10101111])
      ]
    )
  );

  WriteLn('-- the file');
  Check('start only', [$FF, $D8, $FF]);
  Check('no end', Copy(Good, 0, Length(Good) - 2));
  Check('end cut', Copy(Good, 0, Length(Good) - 1));
  Check('no data', Jpeg([Tables, Head, Scan(1, 0, 63, 0, nil)]));
  Check('second block cut', Jpeg([Tables, Frame($C0, 8, 80, 8, [$11]), Scan(1, 0, 63, 0, [0, 0])]));
  Check('segment cut', Copy(Good, 0, 30));
  Check('segment of 1 byte', Jpeg([[$FF, $FE, 0, 1], Tables, Head, Data]));
  Check('unknown marker', Jpeg([Tables, Segment($F0, [1]), Head, Data]));

  WriteLn('-- the header');
  Check('no frame', Jpeg([Tables, Data]));
  Check('nothing', Jpeg([Tables]));
  Check('no scan', Jpeg([Tables, Head]));
  Check('height without a scan', Jpeg([Tables, Head, Segment($DC, [0, 8])]));
  Check('segment of 1 byte after the frame', Jpeg([Tables, Head, [$FF, $FE, 0, 1]]));
  Check('two frames', Jpeg([Tables, Head, Head, Data]));
  Check('width 0', Jpeg([Tables, Frame($C0, 8, 0, 8, [$11]), Data]));
  Check('height 0', Jpeg([Tables, Frame($C0, 8, 8, 0, [$11]), Data]));
  Check('height again', Jpeg([Tables, Head, Data, Segment($DC, [0, 8])]));
  Check('no component', Jpeg([Tables, Frame($C0, 8, 8, 8, nil), Data]));
  Check('component missing', Jpeg([Tables, Segment($C0, [8, 0, 8, 0, 8, 3, 1, $11, 0]), Data]));
  Check('factor 5', Jpeg([Tables, Frame($C0, 8, 8, 8, [$51, $11, $11]), Data]));
  Check('factor 0', Jpeg([Tables, Frame($C0, 8, 8, 8, [$11, $10, $11]), Data]));
  Check('factor 0 of gray', Jpeg([Tables, Frame($C0, 8, 8, 8, [$01]), Data]));
  Check('factors of gray', Jpeg([Tables, Frame($C0, 8, 8, 8, [$22]), Data]));
  Check('10 bits', Jpeg([Tables, Frame($C1, 10, 8, 8, [$11]), Data]));
  Check('12 bits in the baseline', Jpeg([Tables, Frame($C0, 12, 8, 8, [$11]), Data]));

  WriteLn('-- the kinds');
  CheckKind('12 bits', Jpeg([Tables, Frame($C1, 12, 8, 8, [$11]), Data]));
  CheckKind('two components', Jpeg([Tables, Frame($C0, 8, 8, 8, [$11, $11]), Data]));
  CheckKind('four components', Jpeg([Tables, Frame($C2, 8, 8, 8, [$11, $11, $11, $11]), Data]));
  CheckKind('3 to 2', Jpeg([Tables, Frame($C0, 8, 8, 8, [$31, $21, $11]), Data]));
  CheckKind('lossless', Jpeg([Tables, Frame($C3, 8, 8, 8, [$11]), Data]));
  CheckKind('hierarchical', Jpeg([Tables, Frame($DE, 8, 8, 8, [$11]), Data]));
  CheckKind('arithmetic', Jpeg([Tables, Segment($CC, [0, 0]), Frame($C9, 8, 8, 8, [$11]), Data]));
  // The limits come before the kind
  CheckKind('large and lossless', Jpeg([Tables, Frame($C3, 8, 40000, 8, [$11]), Data]));

  WriteLn('-- the tables');
  Check('no steps', Jpeg([Dc, Ac, Head, Data]));
  Check('steps cut', Jpeg([Segment($DB, [0, 1, 2]), Dc, Ac, Head, Data]));
  Check('steps of 3 bytes', Jpeg([Segment($DB, [$20]), Dc, Ac, Head, Data]));
  Check('steps number 4', Jpeg([Segment($DB, [$04]), Dc, Ac, Head, Data]));
  Check('no codes', Jpeg([Steps, Dc, Head, Data]));
  Check('codes cut', Jpeg([Segment($C4, [0, 1, 2]), Head, Data]));
  Check('codes of class 2', Jpeg([Codes($20, [0]), Head, Data]));
  Check('codes number 4', Jpeg([Codes($04, [0]), Head, Data]));
  Check('size 16', Jpeg([Codes($00, [16]), Head, Data]));
  Check(
    'three codes of 1 bit',
    Jpeg([Segment($C4, [0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3]), Head, Data])
  );
  // The scan takes the table that comes before it, so the first one does not matter
  Check('codes replaced', Jpeg([Steps, Codes($00, [4]), Ac, Head, Dc, Data]));

  WriteLn('-- the data');
  Check('no such code', Jpeg([Tables, Head, Scan(1, 0, 63, 0, [$FF, 0, $FF, 0, $FF, 0])]));
  // Four times 16 zeros after the first coefficient
  Check('too many zeros', Jpeg([Tables, Head, Scan(1, 0, 63, 0, [%01010101, $7F])]));

  WriteLn('-- the scans');
  Check('no component', Jpeg([Tables, Head, Segment($DA, [0, 0, 63, 0])]));
  Check('other component', Jpeg([Tables, Head, Scan(2, 0, 63, 0, [$3F])]));
  Check('codes number 4', Jpeg([Tables, Head, Segment($DA, [1, 1, $40, 0, 63, 0])]));
  Check('scan too short', Jpeg([Tables, Head, Segment($DA, [1, 1, 0])]));
  Check('two scans', Jpeg([Tables, Head, Data, Data]));
  Check('one of three', Jpeg([Tables, Frame($C0, 8, 8, 8, [$11, $11, $11]), Data]));

  WriteLn('-- restarts');
  var Two := Join(Tables, Join(Segment($DD, [0, 1]), Frame($C0, 8, 16, 8, [$11])));
  Check('good', Jpeg([Two, Scan(1, 0, 63, 0, [$3F, $FF, $D0, $3F])]));
  Check('missing', Jpeg([Two, Data]));
  Check('second first', Jpeg([Two, Scan(1, 0, 63, 0, [$3F, $FF, $D1, $3F])]));
  Check('interval of 1 byte', Jpeg([Tables, Segment($DD, [1]), Head, Data]));

  WriteLn('-- progressive');
  var Progressive := Join(Tables, Frame($C2, 8, 8, 8, [$11]));
  var First := Scan(1, 0, 0, $01, [$7F]);
  Check('good', Jpeg([Progressive, First, Scan(1, 1, 63, 0, [$7F]), Scan(1, 0, 0, $10, [$7F])]));
  Check('refined', Jpeg([Progressive, First, Scan(1, 0, 0, $10, [$FF, 0])]));
  Check('whole blocks', Jpeg([Progressive, Data]));
  Check('details first', Jpeg([Progressive, Scan(1, 1, 63, 0, [$7F])]));
  Check('refined first', Jpeg([Progressive, Scan(1, 0, 0, $10, [$7F])]));
  Check('the same twice', Jpeg([Progressive, First, First]));
  Check(
    'a bit left out',
    Jpeg([Progressive, Scan(1, 0, 0, $02, [$7F]), Scan(1, 0, 0, $20, [$7F])])
  );
  Check(
    'overlapping',
    Jpeg([Progressive, First, Scan(1, 1, 5, 0, [$7F]), Scan(1, 5, 9, 0, [$7F])])
  );
  Check('backwards', Jpeg([Progressive, First, Scan(1, 5, 4, 0, [$7F])]));
  Check('coefficient 64', Jpeg([Progressive, First, Scan(1, 1, 64, 0, [$7F])]));
  Check('14 bits', Jpeg([Progressive, Scan(1, 0, 0, $0E, [$7F])]));

  WriteLn('-- the limits');
  Check('default side', Jpeg([Tables, Frame($C0, 8, 32769, 1, [$11]), Data]));
  Check('default pixels', Jpeg([Tables, Frame($C0, 8, 10000, 5001, [$11]), Data]));
  // Refused for its length, before room for 200 MB is made
  Check('too short for its size', Jpeg([Tables, Frame($C0, 8, 10000, 5000, [$11]), Data]));

  // The header alone is enough for ReadInfo, and the limits do not matter
  var Info := TPixelImage.ReadInfo(
    Copy(Jpeg([Frame($C2, 8, 65535, 65535, [$22, $11, $11])]), 0, 21)
  );
  WriteLn(Info.Format, ' ', Info.Width, ' x ', Info.Height, ', orientation ', Info.Orientation);
  try
    TPixelImage.ReadInfo([$FF, $D8, $FF, $D9]);
  except
    on E: EImageError do
      WriteLn(E.Message);
  end;
end.
