program IsolatesRun;

// TIsolate.Run starts a new isolate that runs its entry and gives the result to the future
// (docs/spec/isolates.md 12, 14.2): the captured variables are copied when it starts, the
// global variables are the new isolate's own, and the value (a scalar, a string, a record, a
// dynamic array) is copied back. A global routine and a class method named by its type are
// entries too. IsMain and Number tell the isolates apart; the futures go into WaitForAll and
// WaitForAny with the futures of tasks, and Value read twice gives the same value.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

type
  TPoint = record
    X, Y: Integer;
    Name: string;
  end;

  TWork = class
    class function Answer: Integer; static;
  end;

var
  Counter: Integer;

class function TWork.Answer: Integer;
begin
  Result := 42;
end;

function Letters: TArray<string>;
begin
  Result := ['a', 'b', 'c'];
end;

begin
  Counter := 10;
  var N := 20;
  var S := 'hello';
  var F := TIsolate.Run<string>(
    function: string
    begin
      // The child's own Counter, which its initialization left at 0
      Inc(Counter);
      Result := S + ' ' + IntToStr(N) + ' ' + IntToStr(Counter) + ' ' +
        BoolToStr(TIsolate.IsMain, True) + ' ' + IntToStr(TIsolate.Number);
    end);
  // The isolate got the values of the time it started
  N := 0;
  S := '';
  WriteLn(F.Value);
  WriteLn(F.Value);
  WriteLn(Counter, ' ', TIsolate.IsMain, ' ', TIsolate.Number);

  var P := TIsolate.Run<TPoint>(
    function: TPoint
    begin
      Result := Default(TPoint);
      Result.X := 3;
      Result.Y := 4;
      Result.Name := 'p';
    end);
  WriteLn(P.Value.X, ' ', P.Value.Y, ' ', P.Value.Name);

  var L := TIsolate.Run<TArray<string>>(Letters);
  WriteLn(string.Join(',', L.Value));
  WriteLn(TIsolate.Run<Integer>(TWork.Answer).Value);

  var Nested := TIsolate.Run<string>(
    function: string
    begin
      var Inner := TIsolate.Run<Integer>(
        function: Integer
        begin
          Result := TIsolate.Number;
        end);
      Result := IntToStr(TIsolate.Number) + ' started ' + IntToStr(Inner.Value);
    end);
  WriteLn(Nested.Value);

  var T := TIsolate.Run(
    procedure
    begin
      WriteLn('from the other isolate');
    end);
  var Local := TTask.Future<Integer>(function: Integer begin Result := 1 end);
  WriteLn(TTask.WaitForAny([T]));
  TTask.WaitForAll([T, Local]);
  WriteLn(Ord(T.Status), ' ', T.IsDone);
end.
