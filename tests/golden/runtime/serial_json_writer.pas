program SerialJsonWriter;

// TJsonSerialWriter writes each method of TSerialWriter as its JSON form, keeps the place of
// the next value, and turns its own errors and the JSON writer's into ESerializationError.
uses System.SysUtils, System.DateUtils, System.JSON.Types, System.JSON.Writers,
  Puy.Serialization, Puy.Json;

type
  TColor = (Red, Green);

const
  KindNames: array[TSerialErrorKind] of string = ('sekSyntax', 'sekTypeMismatch',
    'sekOutOfRange', 'sekInvalidValue', 'sekMissingRequired', 'sekUnknownKey',
    'sekUnknownSubtype', 'sekUnlistedSubtype', 'sekDepth', 'sekNotSerializable',
    'sekNoConstructor', 'sekDuplicateName');

procedure Show(const E: ESerializationError);
begin
  var Inner := 'nil';
  if E.InnerException <> nil then
    Inner := E.InnerException.ClassName;
  WriteLn('  ', E.ClassName, ': ', E.Message, ' [', KindNames[E.Errors[0].Kind], ', ',
    Length(E.Errors), ' error(s), inner ', Inner, ']');
end;

procedure Values(const Options: TSerialOptions);
begin
  var Text := TJsonTextWriter.Create;
  var W := TJsonSerialWriter.Create(Text, Options);
  W.BeginArray(-1);
  W.WriteNull;
  W.WriteBoolean(True);
  W.WriteBoolean(False);
  W.WriteInt64(9007199254740991);
  W.WriteInt64(9007199254740992);
  W.WriteInt64(-9007199254740991);
  W.WriteInt64(-9007199254740992);
  W.WriteInt64(Low(Int64));
  W.WriteUInt64(9007199254740991);
  W.WriteUInt64(High(UInt64));
  W.WriteDouble(0.1);
  W.WriteDouble(1e21);
  W.WriteSingle(0.1);
  W.WriteCurrency(1.5);
  W.WriteCurrency(2);
  W.WriteCurrency(-0.0001);
  W.WriteString('a"\'#10'é😀'#$D800);
  W.WriteBytes([0, 1, 2, 250, 251, 252, 253]);
  W.WriteBytes([]);
  W.WriteDateTime(EncodeDateTime(2026, 11, 1, 12, 4, 5, 123));
  W.WriteDateTime(EncodeDate(1, 1, 1));
  W.WriteDateTime(EncodeDateTime(1899, 12, 29, 6, 0, 0, 0));
  W.WriteInstant(TInstant.FromUnixMillis(1761966245123));
  W.WriteInstant(TInstant.FromUnixSeconds(0));
  W.WriteEnum('Green', Ord(TColor.Green));
  W.WriteNumber('1E+400');
  W.WriteNumber('-0.10');
  W.BeginObject('TPoint');
  W.WriteName('x');
  W.WriteInt64(1);
  W.WriteName('');
  W.BeginArray(0);
  W.EndArray;
  W.EndObject;
  W.EndArray;
  WriteLn(Text.ToString);
end;

procedure Specials(FloatSpecials: Boolean);
begin
  var Options := TSerialOptions.Default;
  Options.FloatSpecials := FloatSpecials;
  var Text := TJsonTextWriter.Create;
  var W := TJsonSerialWriter.Create(Text, Options);
  W.BeginArray(3);
  var Values: TArray<Double> := [StrToFloat('NaN'), StrToFloat('INF'), StrToFloat('-INF')];
  for var V in Values do
    try
      W.WriteDouble(V);
    except
      on E: ESerializationError do Show(E);
    end;
  try
    W.WriteSingle(StrToFloat('INF'));
  except
    on E: ESerializationError do Show(E);
  end;
  W.EndArray;
  WriteLn('  ', Text.ToString);
end;

procedure Places;
begin
  var W := TJsonSerialWriter.Create(TJsonTextWriter.Create, TSerialOptions.Default);
  Write('[', W.Path, ']');
  W.BeginObject('TUser');
  Write(' [', W.Path, ']');
  W.WriteName('a/b~c');
  Write(' [', W.Path, ']');
  W.BeginArray(2);
  Write(' [', W.Path, ']');
  W.WriteInt64(1);
  Write(' [', W.Path, ']');
  W.BeginObject('TItem');
  W.WriteName('zip');
  Write(' [', W.Path, ']');
  W.WriteString('x');
  Write(' [', W.Path, ']');
  W.EndObject;
  Write(' [', W.Path, ']');
  W.EndArray;
  Write(' [', W.Path, ']');
  W.EndObject;
  WriteLn(' [', W.Path, '] ', W.Writer.ToString);
end;

procedure Errors;
begin
  var Options := TSerialOptions.Default;
  Options.MaxDepth := 2;
  var W := TJsonSerialWriter.Create(TJsonTextWriter.Create, Options);
  W.BeginArray(1);
  W.BeginObject('TItem');
  W.WriteName('deep');
  try
    W.BeginArray(0);
  except
    on E: ESerializationError do Show(E);
  end;
  try
    W.EndArray;
  except
    on E: ESerializationError do Show(E);
  end;
  try
    W.WriteNumber('01');
  except
    on E: ESerializationError do Show(E);
  end;
  try
    W.WriteDateTime(-700000);
  except
    on E: ESerializationError do Show(E);
  end;
  W.WriteNull;
  W.EndObject;
  W.EndArray;
  WriteLn('  ', W.Writer.ToString);

  W := TJsonSerialWriter.Create(TJsonTextWriter.Create, TSerialOptions.Default);
  for var I := 1 to 512 do
    W.BeginArray(1);
  try
    W.BeginObject('TItem');
  except
    on E: ESerializationError do
      WriteLn('  ', E.Errors[0].Message, ' at depth ', W.Writer.Depth, ', path of ',
        Length(E.Errors[0].Path), ' characters');
  end;
  try
    TJsonSerialWriter.Create(nil, TSerialOptions.Default);
  except
    on E: EArgumentException do WriteLn('  ', E.ClassName, ': ', E.Message);
  end;
end;

procedure Indented;
begin
  var Options := TSerialOptions.Default;
  Options.Indent := 2;
  var Text := TJsonTextWriter.Create;
  Text.Formatting := TJsonFormatting.Indented;
  Text.Indentation := Options.Indent;
  var W := TJsonSerialWriter.Create(Text, Options);
  W.BeginObject('TUser');
  W.WriteName('tags');
  W.BeginArray(1);
  W.WriteString('x');
  W.EndArray;
  W.EndObject;
  WriteLn(Text.ToString);
  WriteLn(Ord(W.Format), ' ', W.Options.Indent);
end;

begin
  Values(TSerialOptions.Default);
  var Options := TSerialOptions.Default;
  Options.LargeIntegersAsString := True;
  Values(Options);
  WriteLn('FloatSpecials off:');
  Specials(False);
  WriteLn('FloatSpecials on:');
  Specials(True);
  Places;
  WriteLn('errors:');
  Errors;
  Indented;
end.
