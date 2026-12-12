// Application-owned marshalling only. All native allocations stay in this
// shared shim and the matching native CTranslate2 runtime/CRT domain.
#include "ct2_bridge.h"
#include <ctranslate2/models/whisper.h>
#include <ctranslate2/random.h>
#include <nlohmann/json.hpp>
#include <algorithm>
#include <atomic>
#include <limits>
#include <memory>
#include <mutex>
#include <stdexcept>
#include <string>
#include <typeinfo>
#include <unordered_map>
#include <vector>
namespace {
using ctranslate2::models::Whisper;
using ctranslate2::models::WhisperGenerationResult;
struct Encoded { uint64_t model; ctranslate2::StorageView value; };
struct Error { uint32_t kind; std::string message; };
std::atomic<uint64_t> sequence{1};
std::mutex state_mutex,error_mutex;
std::unordered_map<uint64_t,std::unique_ptr<Whisper>> models;
std::unordered_map<uint64_t,Encoded> encoded;
std::unordered_map<uint64_t,WhisperGenerationResult> results;
std::unordered_map<uint64_t,Error> errors;
uint64_t error(uint32_t kind,const std::string &message) {
  std::lock_guard<std::mutex> lock(error_mutex);
  const auto handle=sequence.fetch_add(1);
  errors.emplace(handle,Error{kind,message});
  return handle;
}
template<class Function> uint64_t guard(Function function) noexcept {
  try { function(); return 0; }
  catch(const std::invalid_argument &e){return error(2,e.what());}
  catch(const std::domain_error &e){return error(2,e.what());}
  catch(const std::length_error &e){return error(2,e.what());}
  catch(const std::range_error &e){return error(2,e.what());}
  catch(const std::underflow_error &e){return error(2,e.what());}
  catch(const std::out_of_range &e){return error(3,e.what());}
  catch(const std::bad_alloc &e){return error(4,e.what());}
  catch(const std::overflow_error &e){return error(5,e.what());}
  catch(const std::bad_cast &e){return error(6,e.what());}
  catch(const std::exception &e){return error(1,e.what());}
  catch(...){return error(1,"Caught an unknown exception!");}
}
template<class T> void pointer(const T *value,size_t count){
  if(count && !value) throw std::invalid_argument("Null bridge buffer");
  if(count>static_cast<size_t>(std::numeric_limits<ptrdiff_t>::max())/sizeof(T))
    throw std::invalid_argument("Bridge buffer exceeds addressable size");
}
Whisper &model(uint64_t id){
  auto found=models.find(id);
  if(found==models.end()) throw std::invalid_argument("Unknown model handle");
  return *found->second;
}
WhisperGenerationResult &result(uint64_t id){
  auto found=results.find(id);
  if(found==results.end()) throw std::invalid_argument("Unknown generation handle");
  return found->second;
}
}
extern "C" {
uint32_t ct2_bridge_abi_version(){return 2;}
size_t ct2_bridge_options_size(){return sizeof(ct2_decode_options);}
size_t ct2_bridge_model_info_size(){return sizeof(ct2_model_info);}
size_t ct2_bridge_result_info_size(){return sizeof(ct2_result_info);}
size_t ct2_bridge_error_info_size(){return sizeof(ct2_error_info);}
uint64_t ct2_bridge_seed(uint32_t seed){return guard([&]{std::lock_guard<std::mutex> lock(state_mutex);ctranslate2::set_random_seed(seed);});}
uint64_t ct2_bridge_vocabulary_inspect(const uint8_t *path,size_t length,uint8_t *output,size_t capacity,size_t *required){
  return guard([&]{
    pointer(path,length);pointer(output,capacity);pointer(required,1);
    std::string directory;if(length)directory.assign(reinterpret_cast<const char*>(path),length);
    ctranslate2::models::ModelFileReader reader(directory);
    ctranslate2::VocabularyInfo info;info.unk_token="<|endoftext|>";info.bos_token="<|startoftranscript|>";info.eos_token="<|endoftext|>";
    auto vocabulary=ctranslate2::models::load_vocabulary(reader,"vocabulary",info);
    if(!vocabulary)throw std::runtime_error("Cannot load the vocabulary from the model directory");
    std::vector<std::string> tokens;std::vector<size_t> roundtrip;
    for(size_t id=0;id<vocabulary->size();++id){const auto &token=vocabulary->to_token(id);tokens.push_back(token);roundtrip.push_back(vocabulary->to_id(token));}
    const auto json=nlohmann::json{{"tokens",tokens},{"roundtrip_ids",roundtrip}}.dump();
    if(capacity && capacity!=json.size())throw std::invalid_argument("Incorrect vocabulary inspection output capacity");
    if(capacity)std::copy(json.begin(),json.end(),output);
    *required=json.size();
  });
}
uint64_t ct2_bridge_model_create(const uint8_t *path,size_t length,uint32_t device,size_t threads,uint64_t *handle,ct2_model_info *info){
  return guard([&]{
    pointer(path,length);pointer(handle,1);pointer(info,1);
    if(device>1)throw std::invalid_argument("Invalid native model configuration");
    std::lock_guard<std::mutex> lock(state_mutex);
    const auto target=device==0?ctranslate2::Device::CPU:ctranslate2::Device::CUDA;
    const auto compute=device==0?ctranslate2::ComputeType::INT8:ctranslate2::ComputeType::FLOAT16;
    ctranslate2::ReplicaPoolConfig config;
    config.num_threads_per_replica=threads;
    std::string model_path;if(length)model_path.assign(reinterpret_cast<const char*>(path),length);
    auto native=std::make_unique<Whisper>(model_path,target,compute,std::vector<int>{0},false,config);
    const ct2_model_info metadata{native->n_mels(),native->num_languages(),native->is_multilingual()?1u:0u};
    const auto id=sequence.fetch_add(1);models.emplace(id,std::move(native));*info=metadata;*handle=id;
  });
}
void ct2_bridge_model_free(uint64_t handle){std::lock_guard<std::mutex> lock(state_mutex);models.erase(handle);}
uint64_t ct2_bridge_encode(uint64_t owner,const float *data,size_t count,size_t mels,size_t frames,uint64_t *output){
  return guard([&]{
    pointer(data,count);pointer(output,1);
    if(!mels||!frames||frames>std::numeric_limits<size_t>::max()/mels||mels*frames!=count
       ||mels>static_cast<size_t>(std::numeric_limits<int64_t>::max())||frames>static_cast<size_t>(std::numeric_limits<int64_t>::max()))
      throw std::invalid_argument("Invalid encoder input dimensions");
    std::lock_guard<std::mutex> lock(state_mutex);
    std::vector<float> copy(data,data+count);
    ctranslate2::StorageView input({1,static_cast<int64_t>(mels),static_cast<int64_t>(frames)},copy,ctranslate2::Device::CPU);
    auto value=model(owner).encode(input,false).get();
    const auto id=sequence.fetch_add(1);encoded.emplace(id,Encoded{owner,std::move(value)});*output=id;
  });
}
void ct2_bridge_encoded_free(uint64_t handle){std::lock_guard<std::mutex> lock(state_mutex);encoded.erase(handle);}
uint64_t ct2_bridge_generate(uint64_t owner,uint64_t encoding,const size_t *prompt,size_t count,const ct2_decode_options *source,uint64_t *output,ct2_result_info *info){
  return guard([&]{
    pointer(prompt,count);pointer(source,1);pointer(output,1);pointer(info,1);pointer(source->suppress_tokens,source->suppress_count);
    std::lock_guard<std::mutex> lock(state_mutex);
    auto found=encoded.find(encoding);
    if(found==encoded.end()||found->second.model!=owner)throw std::invalid_argument("Encoder handle belongs to another model");
    ctranslate2::models::WhisperOptions options;
    options.beam_size=source->beam_size;options.patience=source->patience;options.length_penalty=source->length_penalty;
    options.repetition_penalty=source->repetition_penalty;options.no_repeat_ngram_size=source->no_repeat_ngram_size;
    options.max_length=source->max_length;options.sampling_topk=source->sampling_topk;options.sampling_temperature=source->sampling_temperature;
    options.num_hypotheses=source->num_hypotheses;options.return_scores=source->return_scores!=0;
    options.return_no_speech_prob=source->return_no_speech_prob!=0;options.max_initial_timestamp_index=source->max_initial_timestamp_index;
    options.suppress_blank=source->suppress_blank!=0;
    options.suppress_tokens.clear();
    if(source->suppress_count)options.suppress_tokens.assign(source->suppress_tokens,source->suppress_tokens+source->suppress_count);
    std::vector<size_t> ids;if(count)ids.assign(prompt,prompt+count);
    auto futures=model(owner).generate(found->second.value,std::vector<std::vector<size_t>>{std::move(ids)},options);
    if(futures.size()!=1)throw std::runtime_error("Whisper returned an unexpected batch size");
    auto generated=futures.front().get();
    const ct2_result_info metadata{generated.sequences_ids.size(),generated.scores.size(),generated.no_speech_prob};
    const auto id=sequence.fetch_add(1);results.emplace(id,std::move(generated));*info=metadata;*output=id;
  });
}
uint64_t ct2_bridge_tokens_size(uint64_t handle,size_t hypothesis,size_t *count){return guard([&]{pointer(count,1);std::lock_guard<std::mutex> lock(state_mutex);*count=result(handle).sequences_ids.at(hypothesis).size();});}
uint64_t ct2_bridge_tokens_copy(uint64_t handle,size_t hypothesis,size_t *output,size_t count){return guard([&]{pointer(output,count);std::lock_guard<std::mutex> lock(state_mutex);const auto &values=result(handle).sequences_ids.at(hypothesis);if(values.size()!=count)throw std::invalid_argument("Incorrect token output capacity");if(count)std::copy(values.begin(),values.end(),output);});}
uint64_t ct2_bridge_scores_copy(uint64_t handle,float *output,size_t count){return guard([&]{pointer(output,count);std::lock_guard<std::mutex> lock(state_mutex);const auto &values=result(handle).scores;if(values.size()!=count)throw std::invalid_argument("Incorrect score output capacity");if(count)std::copy(values.begin(),values.end(),output);});}
void ct2_bridge_result_free(uint64_t handle){std::lock_guard<std::mutex> lock(state_mutex);results.erase(handle);}
ct2_error_info ct2_bridge_error_info(uint64_t handle){std::lock_guard<std::mutex> lock(error_mutex);auto found=errors.find(handle);return found==errors.end()?ct2_error_info{1,0}:ct2_error_info{found->second.kind,found->second.message.size()};}
uint32_t ct2_bridge_error_copy(uint64_t handle,uint8_t *output,size_t count){std::lock_guard<std::mutex> lock(error_mutex);auto found=errors.find(handle);if(found==errors.end()||found->second.message.size()!=count||(count&&!output))return 0;if(count)std::copy(found->second.message.begin(),found->second.message.end(),output);errors.erase(found);return 1;}
}
