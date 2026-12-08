// puy-test: log-format=json
program LoggingValuesTypedJson;

// As logging_values_typed, in JSON Lines: the records and instances among the values of the
// fields are written by the typed conversion as JSON nested in the record, the arrays of them
// too, a value that cannot be written (or whose getter raises) as a string with the name of its
// type and the error, and an array of exceptions as exceptions (docs/spec/stdlib/Puy.Logging/
// README.md 5).

uses
  System.SysUtils, Puy.Serialization, Puy.Json, Puy.Logging;

type
  TPoint = record
    X, Y: Integer;
  end;

  TShape = record
    [SerialName('kind')]
    Name: string;
    Corner: TPoint;
  end;

  TUser = class
  private
    FTags: TArray<string>;
  public
    Id: Integer;
    [SerialIgnore]
    Secret: string;
    property Tags: TArray<string> read FTags write FTags;
  end;

  // Points to itself: its JSON never ends
  TNode = class
  public
    Name: string;
    Next: TNode;
  end;

  // Its getter raises
  TFaulty = class
  private
    function GetValue: Integer;
  public
    property Value: Integer read GetValue;
  end;

  // A procedure cannot be written
  TJob = record
    Name: string;
    Run: TProc;
  end;

function TFaulty.GetValue: Integer;
begin
  raise EConvertError.Create('not ready');
end;

var
  P: TPoint;
  S: TShape;
  U: TUser;
  N: TNode;
  Job: TJob;
  Nobody: TUser;
  Faulty: TFaulty;
  Errors: TArray<Exception>;
  Points: TArray<TPoint>;
  Users: TArray<TUser>;
  Ints: TArray<Integer>;
begin
  P.X := 1;
  P.Y := 2;
  S.Name := 'square';
  S.Corner := P;
  U := TUser.Create;
  U.Id := 7;
  U.Secret := 'hidden';
  U.Tags := ['a b', 'c'];
  Log.Info('records', ['point', P, 'shape', S, 'guid', TGUID.Empty]);
  Log.Info('instances', ['user', U, 'nobody', Nobody]);
  Points := [P, P];
  Users := [U, nil];
  Ints := [1, 2];
  Log.Info('arrays', ['points', Points, 'users', Users, 'ints', Ints]);
  Log.Info('groups', [LogGroup('http', ['peer', P])]);
  N := TNode.Create;
  N.Name := 'loop';
  N.Next := N;
  Job.Name := 'job';
  Faulty := TFaulty.Create;
  Log.Warn('cannot write', ['node', N, 'job', Job, 'faulty', Faulty, 'after', 1]);
  Faulty.Free;
  // An array of exceptions is written by the writer of the log, as an exception is
  Errors := [EConvertError.Create('bad id')];
  Log.Info('exceptions', ['errors', Errors]);
  N.Next := nil;
  N.Free;
  // A handler gets the record itself, not its JSON
  var Cap := TLogCapture.Create;
  TLog.SetHandler(Cap);
  Log.Info('captured', ['point', P]);
  TLog.SetHandler(nil);
  WriteLn(Cap.Records[0].Fields[0].Value.IsType<TPoint>, ' ',
    Cap.Records[0].Fields[0].Value.AsType<TPoint>.Y);
  // The built-in handlers write it by the typed conversion
  TLog.SetHandler(TLogJsonHandler.Create);
  Log.Info('json handler', ['point', P]);
  TLog.SetHandler(nil);
  U.Free;
end.
