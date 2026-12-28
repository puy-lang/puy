// Syntax errors of `var A, B: T` (docs/spec/grammar.md 1.4): one diagnostic for each mistake,
// and no E0700 for the names after the first
begin
  var A, B: Integer := 0;
  var C, D := 0;
  var E, F;
  var G, : Integer;
  A := 1;
  B := 2;
  WriteLn(A + B + C + D);
  E := 1;
  F := 2;
  G := 3;
end;

// The same at the top level of the script
var H, I: Integer := 0;
var J, K := 0;
var L, M;
var N, O, P: Integer = 0;
// The names do not count toward the limit of the lookahead for `:=`
var Q1, Q2, Q3, Q4, Q5, Q6, Q7, Q8, Q9, Q10, Q11, Q12, Q13, Q14, Q15, Q16, Q17, Q18, Q19, Q20, Q21, Q22, Q23, Q24, Q25, Q26, Q27, Q28, Q29, Q30, Q31, Q32, Q33, Q34, Q35, Q36, Q37, Q38, Q39, Q40: Integer := 0;
WriteLn(H + I + J + K + N + O + P);
