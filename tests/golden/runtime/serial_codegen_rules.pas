program SerialCodegenRules;

// The rules of the members and their keys (docs/spec/stdlib/Puy.Serialization/README.md 4):
// the names, the attributes, the options that change them, the missing and the unknown keys.
uses System.SysUtils, Puy.Json, Puy.Serialization;

type
  [SerialNaming(TSerialNaming.snCamelCase)]
  [DenyUnknownKeys]
  TUser = record
    UserName: string;
    [Required] Id: Int64;
    [SerialIgnore] Cache: string;
    [SerialName('e-mail')] [JsonName('mail')] Email: string;
    [SerialOmitDefault] Note: string;
  end;

  TPlain = record
    FirstName: string;
    HTTPPort: Integer;
    Count: Integer;
  end;

  TWith = record
    Flag: Boolean;
    [Required] Inner: TPlain;
  end;

procedure Show(const E: ESerializationError);
begin
  WriteLn(E.Message);
  for var X in E.Errors do
    WriteLn('  ', X.ToString);
end;

var
  U: TUser;
  P: TPlain;
  O: TSerialOptions;
begin
  U.UserName := 'a';
  U.Id := 5;
  U.Cache := 'x';
  U.Email := 'm@x';
  WriteLn(TJson.Serialize<TUser>(U));
  U.Note := 'n';
  WriteLn(TJson.Serialize<TUser>(U));
  U := TJson.Deserialize<TUser>('{"userName": "b", "id": 7, "mail": "q"}');
  WriteLn(U.UserName, ' ', U.Id, ' ', U.Email, ' ', U.Cache = '');

  // Options.Naming applies to a type without [SerialNaming]
  P.FirstName := 'f';
  P.HTTPPort := 80;
  O := TSerialOptions.Default;
  for var N := Low(TSerialNaming) to High(TSerialNaming) do
  begin
    O.Naming := N;
    WriteLn(TJson.Serialize<TPlain>(P, O));
  end;
  O := TSerialOptions.Default;
  O.OmitDefaults := True;
  O.Indent := 2;
  WriteLn(TJson.Serialize<TPlain>(P, O));

  // Keys compared without case, and the last of the duplicate keys
  O := TSerialOptions.Default;
  O.CaseInsensitiveKeys := True;
  O.DuplicateKeys := TSerialDuplicateKeys.sdLastWins;
  P := TJson.Deserialize<TPlain>('{"firstname": "g", "COUNT": 1, "count": 2}', O);
  WriteLn(P.FirstName, ' ', P.Count);

  // Unknown keys are skipped unless the options or the type deny them
  P := TJson.Deserialize<TPlain>('{"x": [1, {"y": 2}], "Count": 3}');
  WriteLn(P.Count);
  O := TSerialOptions.Default;
  O.UnknownKeys := TSerialUnknownKeys.ukError;
  try
    TJson.Deserialize<TPlain>('{"x": 1}', O);
  except
    on E: ESerializationError do Show(E);
  end;
  try
    TJson.Deserialize<TUser>('{"userName": 1, "Cache": "c", "z": null}');
  except
    on E: ESerializationError do Show(E);
  end;
  try
    TJson.Deserialize<TWith>('{"Flag": true}');
  except
    on E: ESerializationError do Show(E);
  end;
  try
    TJson.Deserialize<TPlain>('{"Count": 1');
  except
    on E: ESerializationError do Show(E);
  end;
  O := TSerialOptions.Default;
  O.MaxErrors := 2;
  try
    TJson.Deserialize<TPlain>('{"Count": "a", "HTTPPort": "b", "FirstName": 1}', O);
  except
    on E: ESerializationError do Show(E);
  end;
end.
