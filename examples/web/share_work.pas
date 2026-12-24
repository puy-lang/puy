program ShareWork;

// Shares a long count among child processes (docs/guide/web.md): counts the primes below a limit
// alone, then with children that each count a part, and shows how long both took. In the browser
// each child is a Web Worker, so the count uses more than one processor and ends sooner. Build it
// with `puy build --target web share_work.pas`; the page of the template lets a program start
// children.
//
// Arguments ("args" of the page's options): the limit and the number of children. The same
// program runs natively (`puy run share_work.pas`), where the children are processes of the OS.

uses
  Puy.Platform,
  Puy.Process,
  Puy.Tasks,
  System.Diagnostics,
  System.Math,
  System.SysUtils;

const
  // The numbers go out by turns in blocks: the larger ones take longer, and no child gets them all
  BlockSize = 1000;

function IsPrime(N: Integer): Boolean;
begin
  if N < 2 then
    Exit(False);
  var Divisor := 2;
  while Divisor * Divisor <= N do
  begin
    if N mod Divisor = 0 then
      Exit(False);
    Inc(Divisor);
  end;
  Result := True;
end;

// Counts the primes in the blocks Part, Part + Parts, Part + 2 * Parts, …
function CountPrimes(Limit, Part, Parts: Integer): Integer;
begin
  Result := 0;
  var First := Part * BlockSize;
  while First < Limit do
  begin
    for var N := First to First + BlockSize - 1 do
      if (N < Limit) and IsPrime(N) then
        Inc(Result);
    Inc(First, Parts * BlockSize);
  end;
end;

// The same count, each part by a child: this program started again with other arguments.
function CountWithChildren(Limit, Children: Integer): Integer;
begin
  var Counts: TArray<Integer>;
  SetLength(Counts, Children);
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      for var I := 0 to Children - 1 do
      begin
        var Part := I;
        G.Future(
          procedure
          begin
            var Command := TCommand.CreateSelf;
            Command.Args(['part', IntToStr(Limit), IntToStr(Part), IntToStr(Children)]);
            Counts[Part] := StrToInt(Command.Output.StdoutText.Trim);
          end
        );
      end;
    end
  );
  Result := 0;
  for var Count in Counts do
    Inc(Result, Count);
end;

begin
  if ParamStr(1) = 'part' then
  begin
    WriteLn(CountPrimes(StrToInt(ParamStr(2)), StrToInt(ParamStr(3)), StrToInt(ParamStr(4))));
    Exit;
  end;
  var Limit := StrToIntDef(ParamStr(1), 2000000);
  var Children := Max(1, StrToIntDef(ParamStr(2), 4));
  var Watch := TStopwatch.StartNew;
  WriteLn('primes below ', Limit, ': ', CountPrimes(Limit, 0, 1));
  WriteLn('alone: ', Watch.ElapsedMilliseconds, ' ms');
  // A page may not allow children (web-standalone never does)
  if not TCapabilities.Process then
  begin
    WriteLn('this page starts no child processes');
    Exit;
  end;
  Watch := TStopwatch.StartNew;
  WriteLn('primes below ', Limit, ': ', CountWithChildren(Limit, Children));
  WriteLn('with ', Children, ' children: ', Watch.ElapsedMilliseconds, ' ms');
end.
