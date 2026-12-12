class function TCsv.NoHeader(const Options: TCsvOptions): TCsvOptions;
begin
  Result := Options;
  Result.HasHeader := False;
end;

class function TCsv.ReadRowsOf(const Reader: TCsvReader): TArray<TArray<string>>;
begin
  Result := nil;
  var Count := 0;
  var Fields: TArray<string>;
  while Reader.ReadRow(Fields) do
  begin
    if Count = Length(Result) then
      SetLength(Result, Count * 2 + 4);
    Result[Count] := Fields;
    Inc(Count);
  end;
  SetLength(Result, Count);
end;

class function TCsv.ReadTable(const S: string): TArray<TArray<string>>;
begin
  Result := ReadTable(S, TCsvOptions.Default);
end;

class function TCsv.ReadTable(const S: string; const Options: TCsvOptions): TArray<TArray<string>>;
begin
  Result := ReadRowsOf(TCsvReader.Create(S, NoHeader(Options)));
end;

class function TCsv.ReadTableStream(const Stream: TStream): TArray<TArray<string>>;
begin
  Result := ReadTableStream(Stream, TCsvOptions.Default);
end;

class function TCsv.ReadTableStream(
  const Stream: TStream;
  const Options: TCsvOptions
): TArray<TArray<string>>;
begin
  Result := ReadRowsOf(TCsvReader.Create(Stream, NoHeader(Options)));
end;

class function TCsv.WriteTable(const Rows: TArray<TArray<string>>): string;
begin
  Result := WriteTable(Rows, TCsvOptions.Default);
end;

class function TCsv.WriteTable(
  const Rows: TArray<TArray<string>>;
  const Options: TCsvOptions
): string;
begin
  var W := TCsvWriter.Create(Options);
  for var Row in Rows do
    W.WriteRow(Row);
  Result := W.ToString;
end;

class function TCsv.Columns<T>(const Options: TSerialOptions): TArray<string>;
begin
  Result := nil;
  var Opts := Options;
  Opts.OmitDefaults := False;
  var V := System.Default(T);
  try
    try
      SerialRead<T>(TCsvSerialReader.CreateEmpty(Opts), V, CsvShapes);
    except
      on ESerializationError do
      begin
        // A [Required] member is missing from no fields: the value is still made
      end;
    end;
    var W := TCsvSerialWriter.Create(Opts);
    try
      SerialWrite<T>(W, V, CsvShapes);
    except
      on ESerializationError do
      begin
        // No value made (an abstract class with [SerialSubtypes]): the rows give the keys
      end;
    end;
    Result := W.Columns;
  finally
    if not IsRefCountedObject(V) then
      FreeIfClass(V);
  end;
end;

// Reads every row; an instance made before an error is freed (a manually managed one) or
// released (a reference counted one) before the error is raised.
class function TCsv.ReadRows<T>(const Reader: TCsvReader): TArray<T>;
begin
  Result := nil;
  var Options := Reader.Options.Serial;
  var Names: TArray<string>;
  if Reader.Options.HasHeader then
    Names := Reader.Headers
  else
    Names := Columns<T>(Options);
  var R := TCsvSerialReader.Create(Reader, Names, Options);
  var Count := 0;
  try
    while R.NextRow do
    begin
      if Count = Length(Result) then
        SetLength(Result, Count * 2 + 4);
      Result[Count] := System.Default(T);
      Inc(Count);
      SerialRead<T>(R, Result[Count - 1], CsvShapes);
    end;
    R.Finish;
    SetLength(Result, Count);
  except
    for var I := 0 to Count - 1 do
      if not IsRefCountedObject(Result[I]) then
        FreeIfClass(Result[I]);
    Result := nil;
    raise;
  end;
end;

class procedure TCsv.WriteRows<T>(const Rows: TArray<T>; const Writer: TCsvWriter);
begin
  var Options := Writer.Options.Serial;
  var W := TCsvSerialWriter.Create(Options, Columns<T>(Options));
  for var I := 0 to High(Rows) do
    SerialWrite<T>(W, Rows[I], CsvShapes);
  W.WriteTo(Writer, Writer.Options.HasHeader);
end;

class function TCsv.ReadAll<T>(const S: string): TArray<T>;
begin
  Result := ReadRows<T>(TCsvReader.Create(S, TCsvOptions.Default));
end;

class function TCsv.ReadAll<T>(const S: string; const Options: TCsvOptions): TArray<T>;
begin
  Result := ReadRows<T>(TCsvReader.Create(S, Options));
end;

class function TCsv.ReadAllStream<T>(const Stream: TStream): TArray<T>;
begin
  Result := ReadRows<T>(TCsvReader.Create(Stream, TCsvOptions.Default));
end;

class function TCsv.ReadAllStream<T>(const Stream: TStream; const Options: TCsvOptions): TArray<T>;
begin
  Result := ReadRows<T>(TCsvReader.Create(Stream, Options));
end;

class function TCsv.WriteAll<T>(const Rows: TArray<T>): string;
begin
  Result := WriteAll<T>(Rows, TCsvOptions.Default);
end;

class function TCsv.WriteAll<T>(const Rows: TArray<T>; const Options: TCsvOptions): string;
begin
  var W := TCsvWriter.Create(Options);
  WriteRows<T>(Rows, W);
  Result := W.ToString;
end;

class procedure TCsv.WriteAllStream<T>(const Rows: TArray<T>; const Stream: TStream);
begin
  WriteAllStream<T>(Rows, Stream, TCsvOptions.Default);
end;

class procedure TCsv.WriteAllStream<T>(
  const Rows: TArray<T>;
  const Stream: TStream;
  const Options: TCsvOptions
);
begin
  WriteRows<T>(Rows, TCsvWriter.Create(Stream, Options));
end;
