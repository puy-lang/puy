program SerialCodegenShapes;

// E0798 (docs/spec/stdlib/Puy.Serialization/README.md 7.3): a type whose members a format
// cannot hold, with the shapes passed to SerialWrite<T> / SerialRead<T>, and E0713 for shapes
// that are not a constant.
uses Puy.Serialization;

type
  TRow = record
    Name: string;
    Tags: TArray<string>;
  end;

  TFlat = record
    Name: string;
    Count: Integer;
  end;

  TNested = record
    Row: TFlat;
  end;

var
  W: TSerialWriter;
  R: TSerialReader;
  S: TSerialShapes;
  Row: TRow;
  Flat: TFlat;
  N: TNested;
begin
  SerialWrite<TFlat>(W, Flat, []);
  SerialWrite<TRow>(W, Row, []);
  SerialRead<TNested>(R, N, [TSerialShape.ssArray]);
  SerialWrite<TFlat>(W, Flat, S);
end.
