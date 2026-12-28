program StdlibTArrayCopyFillErrors;

// The ranges of TArray.Copy<T> and TArray.Fill<T> are checked before anything is written
// (collections.md 10.4), with the messages of TArray.Sort<T>, the source's first. An element
// passed to a var parameter of a call in progress is neither read nor written; the others are.

uses System.SysUtils, System.Generics.Collections;

var
  A, B: TArray<Integer>;
  S: TArray<string>;

procedure TryCopy(SourceIndex, DestinationIndex, Count: Integer);
begin
  try
    TArray.Copy<Integer>(A, B, SourceIndex, DestinationIndex, Count);
    WriteLn('no error');
  except
    on E: ERangeError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

procedure TryFill(Index, Count: Integer);
begin
  try
    TArray.Fill<Integer>(B, 9, Index, Count);
    WriteLn('no error');
  except
    on E: ERangeError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

procedure WhileLent(var Item: string);
begin
  try
    TArray.Fill<string>(S, 'z');
  except
    on E: EAliasError do
      WriteLn('fill: ', E.Message);
  end;
  try
    TArray.Copy<string>(S, S, 1, 0, 1);
  except
    on E: EAliasError do
      WriteLn('copy from: ', E.Message);
  end;
  try
    TArray.Copy<string>(S, S, 0, 1, 1);
  except
    on E: EAliasError do
      WriteLn('copy to: ', E.Message);
  end;
  TArray.Copy<string>(S, S, 0, 2, 1);
  Item := Item + '!';
end;

begin
  A := [1, 2, 3, 4];
  B := [0, 0, 0];
  TryCopy(0, 0, -1);
  TryCopy(-1, 0, 1);
  TryCopy(2, 0, 3);
  TryCopy(5, 0, 0);
  TryCopy(0, 1, 3);
  TryCopy(0, -1, 1);
  TryCopy(0, MaxInt, 1);
  TryCopy(3, 9, 2);
  TryCopy(4, 3, 0);
  TryFill(0, -1);
  TryFill(-1, 1);
  TryFill(1, 3);
  TryFill(4, 0);
  TryFill(3, 0);
  WriteLn(B[0], ' ', B[1], ' ', B[2]);
  try
    TArray.Copy<Integer>(A, B, 4);
  except
    on E: ERangeError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  S := ['a', 'b', 'c'];
  WhileLent(S[1]);
  WriteLn(S[0], ' ', S[1], ' ', S[2]);
end.
