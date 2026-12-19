// ===== Random numbers (docs/spec/stdlib/System.Math/README.md chapter 7) =====
// Made from the sequence of System's Random (docs/spec/stdlib/System/Random.md), the same steps as
// TRandom of Puy.Random, so RandSeed fixes their values too.

// A random integer from the smaller of AFrom and ATo up to, not including, the larger.
// EInvalidArgument when AFrom = ATo (the range is empty).
function RandomRange(const AFrom, ATo: Integer): Integer;
// A normally distributed random number of the mean Mean and the standard deviation StdDev.
function RandG(Mean, StdDev: Double): Double;
// A random element of AValues. EInvalidArgument for an empty array. The Integer version is chosen
// for an array of Integer (and for [3, 5, 7]), so it is not instantiated then; any other element
// type takes the generic one.
function RandomFrom(const AValues: array of Integer): Integer; overload;
function RandomFrom<T>(const AValues: array of T): T; overload;
