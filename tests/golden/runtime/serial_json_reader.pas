program SerialJsonReader;

// TJsonSerialReader reads JSON in order: each ReadXxx takes the values of its row and records
// an error for the others (the reading goes on), Finish raises the errors collected, and the
// errors of the JSON text stop the reading at once.
uses System.SysUtils, System.DateUtils, System.JSON.Types, System.JSON.Readers,
  Puy.Serialization, Puy.Json;

const
  KindNames: array[TSerialErrorKind] of string = ('sekSyntax', 'sekTypeMismatch',
    'sekOutOfRange', 'sekInvalidValue', 'sekMissingRequired', 'sekUnknownKey',
    'sekUnknownSubtype', 'sekUnlistedSubtype', 'sekDepth', 'sekNotSerializable',
    'sekNoConstructor', 'sekDuplicateName');
  ValueKinds: array[TSerialKind] of string = ('skNull', 'skBoolean', 'skNumber', 'skString',
    'skObject', 'skArray');

// A reader of Text with the parse options taken from Options, as the entry points make it.
function Open(const Text: string; const Options: TSerialOptions): TJsonSerialReader;
begin
  var Parse := TJSONParseOptions.Default;
  if Options.DuplicateKeys = TSerialDuplicateKeys.sdLastWins then
    Parse.DuplicateKeys := TJSONDuplicateKeys.dkLastWins;
  Parse.MaxDepth := Options.MaxDepth;
  Result := TJsonSerialReader.Create(TJsonTextReader.Create(Text, Parse), Options);
end;

procedure Show(const E: ESerializationError);
begin
  var Inner := 'nil';
  if E.InnerException <> nil then
    Inner := E.InnerException.ClassName;
  WriteLn('  ', E.ClassName, ': ', E.Message);
  WriteLn('    inner ', Inner);
  for var Error in E.Errors do
    WriteLn('    ', KindNames[Error.Kind], ' [', Error.Path, '] ', Error.ToString);
end;

procedure Finish(const R: TSerialReader);
begin
  try
    R.Finish;
    WriteLn('  finished');
  except
    on E: ESerializationError do Show(E);
  end;
end;

procedure Report(const R: TSerialReader; const What: string; Ok: Boolean; const Value: string);
begin
  if Ok then
    WriteLn('  ', What, ' ', Value)
  else
    WriteLn('  ', What, ' False (', R.ErrorCount, ' errors)');
end;

procedure Scalars(const Options: TSerialOptions);
begin
  var R := Open('[true, 1, 42, -9223372036854775808, 9223372036854775808, 1.0, 1e2, "12",' +
    ' "1.5", 18446744073709551615, 18446744073709551616, -1, -0, 1.5, 1e400, "NaN",' +
    ' "-Infinity", true, 1e39, 0.1, 1.50000, 1e2, 12345e-4, 0.12345, 922337203685477.5807,' +
    ' 922337203685477.5808, -922337203685477.5808, "a", 1, "AAEC", "AA EC\n+w==", "!!",' +
    ' "2026-11-01", "2026-11-01T12:04", "2026-11-01T12:04:05.1234567", "2026-11-01T12:04:05Z",' +
    ' "2026-11-01T12:04:05+09:00", "x", -0, 1E+2, "1", null]', Options);
  var B: Boolean;
  var I: Int64;
  var U: UInt64;
  var D: Double;
  var S1: Single;
  var C: Currency;
  var S: string;
  var Bytes: TBytes;
  var DT: TDateTime;
  var T: TInstant;
  R.BeginArray;
  R.NextElement;
  Report(R, 'ReadBoolean', R.ReadBoolean(B), BoolToStr(B, True));
  R.NextElement;
  Report(R, 'ReadBoolean', R.ReadBoolean(B), BoolToStr(B, True));
  for var K := 1 to 7 do
  begin
    R.NextElement;
    Report(R, 'ReadInt64 ' + R.Path, R.ReadInt64(I), IntToStr(I));
  end;
  for var K := 1 to 4 do
  begin
    R.NextElement;
    Report(R, 'ReadUInt64 ' + R.Path, R.ReadUInt64(U), IntToStr(U));
  end;
  for var K := 1 to 5 do
  begin
    R.NextElement;
    Report(R, 'ReadDouble ' + R.Path, R.ReadDouble(D), FloatToStr(D));
  end;
  for var K := 1 to 2 do
  begin
    R.NextElement;
    Report(R, 'ReadSingle ' + R.Path, R.ReadSingle(S1), FloatToStr(S1));
  end;
  for var K := 1 to 7 do
  begin
    R.NextElement;
    Report(R, 'ReadCurrency ' + R.Path, R.ReadCurrency(C),
      TValue.From<Currency>(C).ToString);
  end;
  for var K := 1 to 2 do
  begin
    R.NextElement;
    Report(R, 'ReadString ' + R.Path, R.ReadString(S), S);
  end;
  for var K := 1 to 3 do
  begin
    R.NextElement;
    var Hex := '';
    var Ok := R.ReadBytes(Bytes);
    for var X in Bytes do
      Hex := Hex + IntToHex(X, 2);
    Report(R, 'ReadBytes ' + R.Path, Ok, Hex);
  end;
  for var K := 1 to 4 do
  begin
    R.NextElement;
    var Ok := R.ReadDateTime(DT);
    Report(R, 'ReadDateTime ' + R.Path, Ok, FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', DT));
  end;
  for var K := 1 to 2 do
  begin
    R.NextElement;
    Report(R, 'ReadInstant ' + R.Path, R.ReadInstant(T), T.ToString);
  end;
  for var K := 1 to 4 do
  begin
    R.NextElement;
    Report(R, 'ReadNumberText ' + R.Path, R.ReadNumberText(S), S);
  end;
  WriteLn('  NextElement ', R.NextElement, ' [', R.Path, ']');
  Finish(R);
end;

procedure Kinds;
begin
  var R := Open('[null, false, 1, 1.5, "a", {}, []]', TSerialOptions.Default);
  WriteLn('  ', ValueKinds[R.Peek], ' ', R.Peek = TSerialKind.skArray);
  R.BeginArray;
  while R.NextElement do
  begin
    Write('  ', R.Path, ' ', ValueKinds[R.Peek]);
    WriteLn(' null=', R.TryReadNull);
    if R.Path <> '/0' then
      R.Skip;
  end;
  Finish(R);
end;

procedure Objects;
begin
  var R := Open('{"a": {"x": [1, {"y": 2}]}, "b/~": null, "c": [true], "d": 4}',
    TSerialOptions.Default);
  WriteLn('  BeginObject ', R.BeginObject, ' [', R.Path, '] ', R.ChildPath('k'), ' ',
    R.ChildPath(3));
  var Name: string;
  while R.NextName(Name) do
  begin
    WriteLn('  key ', Name, ' [', R.Path, '] ', R.ChildPath('m/n'));
    if Name = 'b/~' then
      WriteLn('  null ', R.TryReadNull)
    else if Name = 'c' then
    begin
      R.BeginArray;
      while R.NextElement do
      begin
        var B: Boolean;
        R.ReadBoolean(B);
        WriteLn('  element [', R.Path, '] ', B, ' ', R.ChildPath(0));
      end;
      WriteLn('  after the array [', R.Path, ']');
    end
    else
      R.Skip;
  end;
  WriteLn('  after the object [', R.Path, ']');
  Finish(R);
end;

procedure TypeKeys;
begin
  var R := Open('[{"$type": "circle", "r": 1}, {"r": {"$type": 1, "s": [{}]}, "$type": "square",' +
    ' "s": 2}, {"$type": 3}, {"r": 1}, [1], "x", {}]', TSerialOptions.Default);
  R.BeginArray;
  while R.NextElement do
  begin
    var Value: string;
    var Found := R.PeekObjectKey('$type', Value);
    Write('  ', R.Path, ' ', Found, ' "', Value, '" ', ValueKinds[R.Peek], ':');
    if R.Peek = TSerialKind.skObject then
    begin
      R.BeginObject;
      var Name: string;
      while R.NextName(Name) do
      begin
        Write(' ', Name);
        R.Skip;
      end;
    end
    else
      R.Skip;
    WriteLn;
  end;
  Finish(R);
end;

procedure Limits;
begin
  var Options := TSerialOptions.Default;
  Options.MaxErrors := 3;
  var R := Open('["a", "b", "c", "d"]', Options);
  try
    R.BeginArray;
    while R.NextElement do
    begin
      var I: Int64;
      if R.ReadInt64(I) then
        WriteLn('  read ', I);
    end;
  except
    on E: ESerializationError do Show(E);
  end;

  R := Open('["a", 1, x]', TSerialOptions.Default);
  try
    R.BeginArray;
    while R.NextElement do
    begin
      var I: Int64;
      if R.ReadInt64(I) then
        WriteLn('  read ', I);
    end;
  except
    on E: ESerializationError do Show(E);
  end;

  Options := TSerialOptions.Default;
  Options.MaxDepth := 2;
  R := Open('{"a": [[1]]}', Options);
  try
    R.Skip;
  except
    on E: ESerializationError do Show(E);
  end;

  R := Open('1 2', TSerialOptions.Default);
  var I: Int64;
  R.ReadInt64(I);
  WriteLn('  read ', I);
  Finish(R);

  R := Open('[123456789012345678901234567890.1234e-26, 1' + StringOfChar('0', 20000) +
    'e-20000, 1' + StringOfChar('0', 20000) + '1e-20000]', TSerialOptions.Default);
  R.BeginArray;
  while R.NextElement do
  begin
    var C: Currency;
    if R.ReadCurrency(C) then
      WriteLn('  currency ', TValue.From<Currency>(C).ToString);
  end;
  Finish(R);

  R := Open('[1, 2]', TSerialOptions.Default);
  R.BeginArray;
  R.NextElement;
  R.ReadInt64(I);
  Finish(R);

  R := Open('1', TSerialOptions.Default);
  try
    R.NextElement;
  except
    on E: ESerializationError do Show(E);
  end;
  R := Open('[{"a": 1}]', TSerialOptions.Default);
  try
    R.BeginArray;
    var Name: string;
    R.NextName(Name);
    WriteLn('  key ', Name);
  except
    on E: ESerializationError do Show(E);
  end;

  R := Open('[]', TSerialOptions.Default);
  try
    R.ReadInt64(I);
    R.ReadInt64(I);
  except
    on E: ESerializationError do Show(E);
  end;
  try
    TJsonSerialReader.Create(nil, TSerialOptions.Default);
  except
    on E: EArgumentException do WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
end;

procedure Duplicates(Keys: TSerialDuplicateKeys);
begin
  var Options := TSerialOptions.Default;
  Options.DuplicateKeys := Keys;
  var R := Open('{"a": 1, "b": 2, "a": 3}', Options);
  try
    R.BeginObject;
    var Name: string;
    while R.NextName(Name) do
    begin
      var I: Int64;
      R.ReadInt64(I);
      WriteLn('  ', Name, ' = ', I);
    end;
    Finish(R);
  except
    on E: ESerializationError do Show(E);
  end;
end;

procedure Recorded;
begin
  var R := Open('{}', TSerialOptions.Default);
  R.AddError(TSerialErrorKind.sekMissingRequired, '/address/zip', 'missing required key "zip"');
  R.AddError(TSerialErrorKind.sekUnknownKey, '', 'unknown key "foo"');
  WriteLn('  errors ', R.ErrorCount);
  R.Skip;
  Finish(R);
end;

begin
  WriteLn('scalars:');
  Scalars(TSerialOptions.Default);
  WriteLn('scalars with LargeIntegersAsString and FloatSpecials:');
  var Options := TSerialOptions.Default;
  Options.LargeIntegersAsString := True;
  Options.FloatSpecials := True;
  Scalars(Options);
  WriteLn('kinds:');
  Kinds;
  WriteLn('objects:');
  Objects;
  WriteLn('type keys:');
  TypeKeys;
  WriteLn('limits:');
  Limits;
  WriteLn('duplicate keys (sdError):');
  Duplicates(TSerialDuplicateKeys.sdError);
  WriteLn('duplicate keys (sdLastWins):');
  Duplicates(TSerialDuplicateKeys.sdLastWins);
  WriteLn('recorded:');
  Recorded;
end.
