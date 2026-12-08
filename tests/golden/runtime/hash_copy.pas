program HashCopy;

// A hash in progress is a value: assigning the record copies the state on the next update of
// either side (copy on write; docs/spec/stdlib/System.Hash/README.md 3), wherever the record
// lives. Finishing forbids updates until Reset.
uses
  System.SysUtils, System.Hash;

type
  THolder = class
    Hash: THashSHA2;
  end;

procedure UpdateCopy(H: THashSHA2);
begin
  H.Update('c');
  WriteLn('copy in the routine: ', H.HashAsString = THashSHA2.GetHashString('abc'));
end;

begin
  var Ab := THashSHA2.GetHashString('ab');
  var Abc := THashSHA2.GetHashString('abc');
  var Abx := THashSHA2.GetHashString('abx');

  // Assign, then update one side, then the other
  var A := THashSHA2.Create;
  A.Update('ab');
  var B := A;
  B.Update('c');
  A.Update('x');
  WriteLn('B is abc: ', B.HashAsString = Abc);
  WriteLn('A is abx: ', A.HashAsString = Abx);

  // The original updated after the assignment leaves the copy
  var C := THashSHA2.Create;
  C.Update('ab');
  var D := C;
  C.Update('c');
  WriteLn('C is abc: ', C.HashAsString = Abc);
  WriteLn('D is ab: ', D.HashAsString = Ab);

  // A record never created nor updated is a fresh SHA-256 hash, and its copies are independent
  var E := Default(THashSHA2);
  var F := E;
  E.Update('ab');
  F.Update('abc');
  WriteLn('default E is ab: ', E.HashAsString = Ab);
  WriteLn('default F is abc: ', F.HashAsString = Abc);

  // An element of an array, a field of an instance, a value parameter
  var G := THashSHA2.Create;
  G.Update('ab');
  var Arr: TArray<THashSHA2>;
  SetLength(Arr, 2);
  Arr[0] := G;
  Arr[1] := G;
  Arr[0].Update('c');
  WriteLn('element 0 is abc: ', Arr[0].HashAsString = Abc);
  WriteLn('element 1 is ab: ', Arr[1].HashAsString = Ab);
  var Holder := THolder.Create;
  try
    Holder.Hash := G;
    Holder.Hash.Update('x');
    WriteLn('field is abx: ', Holder.Hash.HashAsString = Abx);
  finally
    Holder.Free;
  end;
  UpdateCopy(G);
  WriteLn('G is ab: ', G.HashAsString = Ab);

  // Copies of the other hashes
  var M := THashMD5.Create;
  M.Update('a');
  var N := M;
  N.Update('bc');
  WriteLn('MD5 copy: ', M.HashAsString = THashMD5.GetHashString('a'), ' ',
    N.HashAsString = THashMD5.GetHashString('abc'));
  var S := THashSHA1.Create;
  S.Update('a');
  var T := S;
  T.Update('bc');
  WriteLn('SHA-1 copy: ', S.HashAsString = THashSHA1.GetHashString('a'), ' ',
    T.HashAsString = THashSHA1.GetHashString('abc'));

  // Finishing: the hash can be read again, an update raises until Reset
  var H := THashSHA2.Create(TSHA2Version.SHA512_256);
  H.Update('abc');
  WriteLn('twice: ', H.HashAsString = H.HashAsString);
  try
    H.Update('d');
  except
    on Ex: EHashException do
      WriteLn(Ex.ClassName, ': ', Ex.Message);
  end;
  H.Reset;
  H.Update('abc');
  WriteLn('after Reset: ', H.HashAsString = THashSHA2.GetHashString('abc', TSHA2Version.SHA512_256));
  var Empty := THashMD5.Create;
  WriteLn('nothing hashed: ', Empty.HashAsString);

  // A length outside the data
  var K := THashSHA2.Create;
  try
    K.Update(TEncoding.UTF8.GetBytes('abc'), 4);
  except
    on Ex: EArgumentOutOfRangeException do
      WriteLn(Ex.ClassName, ': ', Ex.Message);
  end;
  K.Update(TEncoding.UTF8.GetBytes('abc'), 2);
  WriteLn('K is ab: ', K.HashAsString = Ab);
end.
