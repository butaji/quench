// Functions of the program that are named like something of the library: theirs count.
function escape(x){ return 'own'+x }
function f(){ return escape } console.log(escape('é'), f()('1'));
