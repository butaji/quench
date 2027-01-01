// DeltaBlue: walk a plan, a list of constraints of two classes, and let each write one variable from another.
#include <cstdio>
#include <cstdlib>
#include <vector>
struct Variable { long value; };
struct Constraint { virtual void execute() = 0; virtual ~Constraint() {} };
struct Equal : Constraint { Variable *from, *to; Equal(Variable *a, Variable *b) : from(a), to(b) {} void execute() override { to->value = from->value; } };
struct Stay : Constraint { Variable *from; Stay(Variable *a) : from(a) {} void execute() override {} };
int main(int argc, char **argv) {
    long rounds = argc > 1 ? strtol(argv[1], nullptr, 10) : 0, sum = 0;
    std::vector<Constraint *> plan;
    Variable *first = new Variable{3}, *last = first;
    for (long i = 0; i < 100; i++) {
        Variable *next = new Variable{i};
        plan.push_back(new Equal(last, next));
        if (i % 10 == 0) plan.push_back(new Stay(next));
        last = next;
    }
    for (long r = 0; r < rounds; r++) {
        first->value = r;
        for (Constraint *c : plan) c->execute();
        sum += last->value;
    }
    printf("%ld\n", sum);
}
