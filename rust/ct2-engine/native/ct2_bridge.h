#pragma once
#include <stddef.h>
#include <stdint.h>
#if defined(_WIN32)
#define CT2_EXPORT __declspec(dllexport)
#else
#define CT2_EXPORT __attribute__((visibility("default")))
#endif
#ifdef __cplusplus
extern "C" {
#endif
typedef struct {
  size_t beam_size;
  float patience, length_penalty, repetition_penalty;
  size_t no_repeat_ngram_size, max_length, sampling_topk;
  float sampling_temperature;
  size_t num_hypotheses;
  uint32_t return_scores, return_no_speech_prob;
  size_t max_initial_timestamp_index;
  uint32_t suppress_blank;
  const int32_t *suppress_tokens;
  size_t suppress_count;
} ct2_decode_options;
typedef struct { size_t n_mels, num_languages; uint32_t multilingual; } ct2_model_info;
typedef struct { size_t hypotheses, scores; float no_speech_prob; } ct2_result_info;
typedef struct { uint32_t kind; size_t message_bytes; } ct2_error_info;
CT2_EXPORT uint32_t ct2_bridge_abi_version(void);
CT2_EXPORT size_t ct2_bridge_options_size(void);
CT2_EXPORT size_t ct2_bridge_model_info_size(void);
CT2_EXPORT size_t ct2_bridge_result_info_size(void);
CT2_EXPORT size_t ct2_bridge_error_info_size(void);
CT2_EXPORT uint64_t ct2_bridge_seed(uint32_t seed);
CT2_EXPORT uint64_t ct2_bridge_vocabulary_inspect(const uint8_t *path,size_t path_bytes,uint8_t *output,size_t capacity,size_t *required);
CT2_EXPORT uint64_t ct2_bridge_model_create(const uint8_t *path,size_t path_bytes,uint32_t device,size_t threads,uint64_t *handle,ct2_model_info *info);
CT2_EXPORT void ct2_bridge_model_free(uint64_t handle);
CT2_EXPORT uint64_t ct2_bridge_encode(uint64_t model,const float *data,size_t count,size_t mels,size_t frames,uint64_t *encoded);
CT2_EXPORT void ct2_bridge_encoded_free(uint64_t handle);
CT2_EXPORT uint64_t ct2_bridge_generate(uint64_t model,uint64_t encoded,const size_t *prompt,size_t prompt_count,const ct2_decode_options *options,uint64_t *result,ct2_result_info *info);
CT2_EXPORT uint64_t ct2_bridge_tokens_size(uint64_t result,size_t hypothesis,size_t *count);
CT2_EXPORT uint64_t ct2_bridge_tokens_copy(uint64_t result,size_t hypothesis,size_t *output,size_t count);
CT2_EXPORT uint64_t ct2_bridge_scores_copy(uint64_t result,float *output,size_t count);
CT2_EXPORT void ct2_bridge_result_free(uint64_t handle);
CT2_EXPORT ct2_error_info ct2_bridge_error_info(uint64_t handle);
CT2_EXPORT uint32_t ct2_bridge_error_copy(uint64_t handle,uint8_t *output,size_t count);
#ifdef __cplusplus
}
#endif
