program SerialRecorder;

// TSerialRecorder records each call as one line in the form of the specification, keeps the
// limit of the depth, and reports the format it was made with.
uses System.SysUtils, System.DateUtils, Puy.Serialization;

begin
  var R := TSerialRecorder.Create;
  R.BeginObject('TUser');
  R.WriteName('Id');
  R.WriteInt64(-1);
  R.WriteName('Name');
  R.WriteString('a\b'#10#13#9#0#31' é😀');
  R.WriteName('Empty');
  R.WriteString('');
  R.WriteName('Pair');
  R.BeginObject('TPair<string,Integer>');
  R.WriteName('');
  R.WriteNull;
  R.EndObject;
  R.WriteName('Tags');
  R.BeginArray(-1);
  R.WriteUInt64(High(UInt64));
  R.WriteDouble(0.1);
  R.WriteDouble(1e21);
  R.WriteDouble(StrToFloat('NaN'));
  R.WriteSingle(0.1);
  R.WriteCurrency(1.5);
  R.WriteCurrency(-0.0001);
  R.WriteBoolean(True);
  R.WriteBoolean(False);
  R.WriteBytes([0, 10, 27, 255]);
  R.WriteBytes([]);
  R.WriteDateTime(EncodeDateTime(2026, 11, 1, 12, 4, 5, 123));
  R.WriteInstant(TInstant.FromUnixMillis(1761966245120));
  R.WriteEnum('Green', 1);
  R.WriteNumber('1E+400');
  R.EndArray;
  R.EndObject;
  Write(R.ToString);
  WriteLn(Ord(R.Format), ' [', R.Path, ']');

  var Options := TSerialOptions.Default;
  Options.MaxDepth := 1;
  R := TSerialRecorder.Create(Options, TSerialFormat.sfToml);
  R.BeginArray(2);
  try
    R.BeginArray(0);
  except
    on E: ESerializationError do WriteLn(E.Message);
  end;
  R.WriteInt64(1);
  try
    R.WriteDateTime(-700000);
  except
    on E: ESerializationError do WriteLn(E.Message);
  end;
  R.EndArray;
  Write(R.ToString);
  WriteLn(Ord(R.Format), ' ', R.Options.MaxDepth);
  WriteLn('[', TSerialRecorder.Create.ToString, ']');
end.
