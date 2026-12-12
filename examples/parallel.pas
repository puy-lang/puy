program Parallel;

// Using several cores with isolates. Each isolate has its own heap, so values passed in and
// out are copied: TIsolate.Run<T> starts one and returns a future, TParallel.Map splits an
// array over several, a TChannel<T> streams values between them, and TShared<T> lets every
// isolate read one frozen value without copying it whole.

uses
  Puy.Isolates,
  Puy.Tasks,
  System.SysUtils;

type
  TRange = record
    Low, High: Integer;
  end;

  TWordStat = record
    Word: string;
    Letters: Integer;
    Vowels: Integer;
  end;

function IsPrime(N: Integer): Boolean;
begin
  if N < 2 then
    Exit(False);
  var D := 2;
  while D * D <= N do
  begin
    if N mod D = 0 then
      Exit(False);
    Inc(D);
  end;
  Result := True;
end;

// A global routine can be handed to an isolate as it is.
function CountPrimes(const R: TRange): Integer;
begin
  Result := 0;
  for var N := R.Low to R.High do
    if IsPrime(N) then
      Inc(Result);
end;

function Stat(const Word: string): TWordStat;
begin
  Result := Default(TWordStat);
  Result.Word := Word;
  Result.Letters := Length(Word);
  for var C in Word.ToLower do
    if Pos(C, 'aeiou') > 0 then
      Inc(Result.Vowels);
end;

procedure SplitWork;
begin
  // One isolate per range; the main isolate waits for each future's value.
  var Ranges: TArray<TRange> := nil;
  for var I := 0 to 3 do
  begin
    var R := Default(TRange);
    R.Low := I * 5000 + 1;
    R.High := (I + 1) * 5000;
    Ranges := Ranges + [R];
  end;
  var Futures: TArray<IFuture<Integer>> := nil;
  for var R in Ranges do
    // The anonymous method captures R, which is copied when the isolate starts.
    Futures := Futures + [
      TIsolate.Run<Integer>(
        function: Integer
        begin
          Result := CountPrimes(R);
        end
      )
    ];
  var Total := 0;
  for var I := 0 to High(Futures) do
  begin
    WriteLn(Format('primes in %5d..%5d: %d', [Ranges[I].Low, Ranges[I].High, Futures[I].Value]));
    Total := Total + Futures[I].Value;
  end;
  WriteLn('primes up to 20000: ', Total);
end;

procedure MapWords;
begin
  // TParallel.Map keeps the order of the items, whichever isolate handled them.
  var Words: TArray<string> := ['isolate', 'channel', 'future', 'Pascal', 'queue'];
  var Stats := TParallel.Map<string, TWordStat>(Words, Stat);
  for var S in Stats do
    WriteLn(Format('%-8s %d letters, %d vowels', [S.Word, S.Letters, S.Vowels]));
end;

procedure StreamResults;
begin
  // A channel can cross isolates: the worker sends each result as soon as it has it.
  var Results := TChannel<string>.Create(8);
  var Limits: TArray<Integer> := [10, 100, 1000];
  var Worker := TIsolate.Run(
    procedure
    begin
      for var Limit in Limits do
      begin
        var R := Default(TRange);
        R.Low := 1;
        R.High := Limit;
        Results.Send(Format('%d primes below %d', [CountPrimes(R), Limit]));
      end;
      Results.Close;
    end
  );
  for var Line in Results do
    WriteLn('from the worker: ', Line);
  Worker.Wait;
end;

procedure ShareTable;
begin
  // TShared<T> freezes the value once; isolates read the parts they need.
  var Table := TShared<TArray<string>>.Create(['zero', 'one', 'two', 'three', 'four']);
  var Picks := TParallel.Map<Integer, string>(
    [4, 1, 3],
    function(const I: Integer): string
    begin
      Result := Table.Value[I];
    end
  );
  WriteLn('picked: ', string.Join(', ', Picks));
end;

begin
  WriteLn('main isolate: ', TIsolate.IsMain);
  SplitWork;
  MapWords;
  StreamResults;
  ShareTable;
end.
