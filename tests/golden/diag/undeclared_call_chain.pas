program UndeclaredCallChain;

// A chain of 30 calls on an undeclared receiver is one E0700, reported at once: each call
// used to analyze its receiver several times, and the time grew exponentially with the chain

var
  S: string;
begin
  Foo.Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x');
  S := Bar.Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x').Append('x');
end.
