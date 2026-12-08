program SerialCodegenEntries;

// The entries of TJson (docs/spec/stdlib/Puy.Json/README.md 1, 4): the example of chapter 4,
// the streams with MaxBytes, and SerialWrite<T> called with a writer of one's own (the calls the
// generated code makes, as TSerialRecorder records them).
uses System.SysUtils, System.Classes, Puy.Json, Puy.Serialization;

type
  [SerialNaming(TSerialNaming.snCamelCase)]
  TUser = record
    UserName: string;
    [Required] Id: Int64;
    [SerialIgnore] Cache: string;
  end;

  TAddress = record
    Zip: string;
  end;

  TPerson = class
  public
    Id: Integer;
    Name: string;
    Address: TAddress;
    Tags: TArray<string>;
  end;

var
  U: TUser;
  P: TPerson;
  M: TBytesStream;
begin
  U := TJson.Deserialize<TUser>('{"userName": "a", "id": 1}');
  WriteLn(TJson.Serialize<TUser>(U));
  try
    TJson.Deserialize<TUser>('{"userName": 1}');
  except
    on E: ESerializationError do
      WriteLn(E.Message);
  end;

  M := TBytesStream.Create;
  TJson.SerializeStream<TUser>(U, M);
  WriteLn(M.Size);
  M.Position := 0;
  U := TJson.DeserializeStream<TUser>(M);
  WriteLn(U.UserName, ' ', U.Id);
  M.Position := 0;
  try
    TJson.DeserializeStream<TUser>(M, TSerialOptions.Default, 10);
  except
    on E: ESerializationError do
      WriteLn(E.Message);
  end;

  // The calls of docs/spec/stdlib/Puy.Serialization/README.md 2.3
  P := TPerson.Create;
  P.Id := 1;
  P.Name := 'a';
  P.Tags := ['x'];
  var R := TSerialRecorder.Create;
  SerialWrite<TPerson>(R, P, [TSerialShape.ssNested, TSerialShape.ssArray,
    TSerialShape.ssNull]);
  Write(R.ToString);
  WriteLn(TJson.Serialize<TPerson>(P));
  P.Free;
end.
