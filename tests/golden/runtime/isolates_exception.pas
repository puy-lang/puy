program IsolatesException;

// An exception the entry of an isolate ends with is made again with its class and fields where
// the future is waited for (docs/spec/isolates.md 4.1, 14.2): Value and Wait raise it, the same
// object each time, its stack trace the frames of the other isolate, the isolate boundary and
// where it was waited for (the last wait). An exception of a class that cannot be passed becomes
// EIsolateError (Halt in an isolate ends the program: isolates_halt). A nil entry, a negative
// memory limit and an isolate past its memory limit raise. The last future is waited for
// outside any handler: the program ends with its exception.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

type
  EParse = class(Exception)
  public
    Line: Integer;
  end;

  {$WARN non-transferable-exception OFF}
  EHeld = class(Exception)
  public
    Held: TObject;
  end;

procedure Parse;
var
  E: EParse;
begin
  E := EParse.Create('bad header');
  E.Line := 12;
  raise E;
end;

procedure Show(const T: ITask);
begin
  try
    T.Wait;
    WriteLn('no exception');
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

procedure WaitHere(const T: ITask);
begin
  T.Wait;
end;

begin
  var F := TIsolate.Run<Integer>(
    function: Integer
    begin
      Parse;
      Result := 0;
    end);
  var First: Exception := nil;
  try
    WriteLn(F.Value);
  except
    on E: EParse do
    begin
      First := E;
      WriteLn(E.ClassName, ': ', E.Message, ' at line ', E.Line);
      WriteLn(E.StackTrace);
    end;
  end;
  try
    WaitHere(F);
  except
    on E: EParse do
    begin
      WriteLn(E = First);
      WriteLn(E.StackTrace);
    end;
  end;
  WriteLn(Ord(F.Status), ' ', F.IsDone);

  Show(TIsolate.Run(procedure begin raise EHeld.Create('held') end));
  var H := TIsolate.Run(procedure begin raise EHeld.Create('held') end);
  try
    H.Wait;
  except
    on E: EIsolateError do
      WriteLn(E.OriginalClassName);
  end;

  var NilProc: TIsolateProc := nil;
  try
    TIsolate.Run(NilProc);
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  var Options := Default(TIsolateOptions);
  Options.MemoryLimit := -1;
  try
    TIsolate.Run(procedure begin end, Options);
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  Options.MemoryLimit := 100000;
  Show(TIsolate.Run(
    procedure
    var
      A: TArray<Int64>;
    begin
      SetLength(A, 1000000);
      WriteLn(Length(A));
    end, Options));

  WaitHere(TIsolate.Run(procedure begin Parse end));
end.
