// C++ Node-API addon: exercises C++ exceptions caught inside callbacks, thread_local state,
// std::thread, and heap allocation. Only the C Node-API (node_api.h) is used; results go to JS.
#include <node_api.h>
#include <cstdint>
#include <stdexcept>
#include <string>
#include <thread>
#include <vector>

namespace {

// Each thread gets its own log; the main thread's log counts JavaScript calls.
thread_local std::string call_log;

// Throws for negative input so that callers can exercise the catch path.
int checked_square(int value) {
  if (value < 0) {
    throw std::invalid_argument("negative input: " + std::to_string(value));
  }
  return value * value;
}

// Reads argument 0 as an int32. Returns false when it is missing or not a number.
bool int_arg(napi_env env, napi_callback_info info, int32_t* out) {
  size_t argc = 1;
  napi_value argv[1] = {nullptr};
  if (napi_get_cb_info(env, info, &argc, argv, nullptr, nullptr) != napi_ok ||
      argc < 1) {
    return false;
  }
  return napi_get_value_int32(env, argv[0], out) == napi_ok;
}

napi_value make_int(napi_env env, int64_t value) {
  napi_value result = nullptr;
  napi_create_int64(env, value, &result);
  return result;
}

// Appends to the thread-local log and returns its length.
napi_value Count(napi_env env, napi_callback_info) {
  call_log.push_back('x');
  return make_int(env, static_cast<int64_t>(call_log.size()));
}

// Squares its argument; a negative argument throws a C++ exception that is caught here
// and reported to JavaScript as an ordinary Error with code CXX.
napi_value Checked(napi_env env, napi_callback_info info) {
  int32_t value = 0;
  if (!int_arg(env, info, &value)) {
    napi_throw_type_error(env, nullptr, "expected an integer");
    return nullptr;
  }
  try {
    return make_int(env, checked_square(value));
  } catch (const std::exception& error) {
    napi_throw_error(env, "CXX", error.what());
    return nullptr;
  }
}

// Sums squares of 0..n-1 on four std::threads. Returns [total, failed, logA, logB, logC, logD]
// where each log is the worker's own thread_local length (each worker should see exactly 1).
void sum_slice(int from, int to, int64_t* partial, int* failed, size_t* seen) {
  try {
    for (int i = from; i < to; ++i) {
      *partial += checked_square(i);
    }
  } catch (const std::exception&) {
    *failed = 1;
  }
  call_log.push_back('y');
  *seen = call_log.size();
}

napi_value ThreadSum(napi_env env, napi_callback_info info) {
  int32_t n = 0;
  if (!int_arg(env, info, &n) || n < 0) {
    napi_throw_type_error(env, nullptr, "expected a non-negative integer");
    return nullptr;
  }
  constexpr int kWorkers = 4;
  int64_t partial[kWorkers] = {0, 0, 0, 0};
  int failed[kWorkers] = {0, 0, 0, 0};
  size_t seen[kWorkers] = {0, 0, 0, 0};
  std::vector<std::thread> workers;
  for (int w = 0; w < kWorkers; ++w) {
    int from = static_cast<int>(static_cast<int64_t>(n) * w / kWorkers);
    int to = static_cast<int>(static_cast<int64_t>(n) * (w + 1) / kWorkers);
    workers.emplace_back(sum_slice, from, to, &partial[w], &failed[w], &seen[w]);
  }
  for (std::thread& worker : workers) {
    worker.join();
  }
  int64_t total = 0;
  for (int64_t value : partial) {
    total += value;
  }
  napi_value result = nullptr;
  napi_create_array_with_length(env, 6, &result);
  napi_set_element(env, result, 0, make_int(env, total));
  napi_set_element(env, result, 1, make_int(env, failed[0] + failed[1] + failed[2] + failed[3]));
  for (int w = 0; w < kWorkers; ++w) {
    napi_set_element(env, result, static_cast<uint32_t>(w + 2),
                     make_int(env, static_cast<int64_t>(seen[w])));
  }
  return result;
}

// Allocates an int array and a std::string with new/delete, copies the array into a vector,
// and returns the sum of 0..n-1.
napi_value Alloc(napi_env env, napi_callback_info info) {
  int32_t n = 0;
  if (!int_arg(env, info, &n) || n < 0) {
    napi_throw_type_error(env, nullptr, "expected a non-negative integer");
    return nullptr;
  }
  int* raw = new int[n > 0 ? n : 1];
  for (int32_t i = 0; i < n; ++i) {
    raw[i] = i;
  }
  std::vector<int> values(raw, raw + n);
  delete[] raw;
  std::string* label = new std::string("alloc:" + std::to_string(n));
  int64_t sum = 0;
  for (int value : values) {
    sum += value;
  }
  delete label;
  return make_int(env, sum);
}

}  // namespace

NAPI_MODULE_INIT() {
  napi_property_descriptor properties[] = {
      {"count", nullptr, Count, nullptr, nullptr, nullptr, napi_enumerable, nullptr},
      {"checked", nullptr, Checked, nullptr, nullptr, nullptr, napi_enumerable, nullptr},
      {"threadSum", nullptr, ThreadSum, nullptr, nullptr, nullptr, napi_enumerable, nullptr},
      {"alloc", nullptr, Alloc, nullptr, nullptr, nullptr, napi_enumerable, nullptr},
  };
  napi_define_properties(env, exports, sizeof(properties) / sizeof(properties[0]), properties);
  return exports;
}
