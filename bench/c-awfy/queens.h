#pragma once

#include <algorithm>
#include <any>

#include "benchmark.h"

class Queens : public Benchmark {
 private:
  int32_t board_size{8};
  bool* free_maxs{nullptr};
  bool* free_rows{nullptr};
  bool* free_mins{nullptr};
  int32_t* queen_rows{nullptr};

  bool queens() {
    free_rows = new bool[board_size];
    std::fill_n(free_rows, board_size, true);
    free_maxs = new bool[2 * board_size];
    std::fill_n(free_maxs, 2 * board_size, true);
    free_mins = new bool[2 * board_size];
    std::fill_n(free_mins, 2 * board_size, true);
    queen_rows = new int32_t[board_size];
    std::fill_n(queen_rows, board_size, -1);

    const bool result = place_queen(0);

    delete[] free_rows;
    delete[] free_maxs;
    delete[] free_mins;
    delete[] queen_rows;

    return result;
  }

  bool place_queen(int32_t c) {
    for (int32_t r = 0; r < board_size; r += 1) {
      if (get_row_column(r, c)) {
        queen_rows[r] = c;
        set_row_column(r, c, false);

        if (c == board_size - 1) {
          return true;
        }

        if (place_queen(c + 1)) {
          return true;
        }
        set_row_column(r, c, true);
      }
    }
    return false;
  }

  bool get_row_column(int32_t r, int32_t c) {
    return free_rows[r] && free_maxs[c + r] &&
           free_mins[c - r + board_size - 1];
  }

  void set_row_column(int32_t r, int32_t c, bool v) {
    free_rows[r] = v;
    free_maxs[c + r] = v;
    free_mins[c - r + board_size - 1] = v;
  }

 public:
  std::any benchmark() override {
    board_size = 8 * scale;
    bool result = true;
    for (int32_t i = 0; i < 10; i += 1) {
      result = result && queens();
    }
    return result;
  }

  bool verify_result(std::any result) override {
    return std::any_cast<bool>(result);
  }
};
