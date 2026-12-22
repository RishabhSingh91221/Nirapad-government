package com.nirapad.citizen.net

import com.google.gson.annotations.SerializedName
import com.nirapad.citizen.BuildConfig
import com.nirapad.citizen.app.CitizenSessionStore
import okhttp3.OkHttpClient
import retrofit2.Response
import retrofit2.Retrofit
import retrofit2.converter.gson.GsonConverterFactory
import retrofit2.http.Body
import retrofit2.http.GET
import retrofit2.http.POST

data class CitizenLogin(val username: String, val password: String)

data class CitizenSessionResponse(
    val status: String,
    @SerializedName("account_id") val accountId: Long,
    @SerializedName("csrf_token") val csrfToken: String,
    val token: String?,
)

/** Matches crates/server/src/http/citizen.rs: SubmitRequest. `day` is days since 1970-01-01. */
data class SubmitRecommendation(
    @SerializedName("unit_id") val unitId: Long,
    val category: String,
    val body: String,
    val day: Int,
)

/** Matches RecResponse in the same file. */
data class RecommendationView(
    val id: Long,
    @SerializedName("unit_id") val unitId: Long,
    val category: String,
    val body: String,
    @SerializedName("review_priority") val reviewPriority: Boolean,
    val decision: String?,
)

interface CitizenApi {
    @POST("v1/auth/login")
    suspend fun login(@Body body: CitizenLogin): Response<CitizenSessionResponse>

    @POST("v1/recommendations")
    suspend fun submit(@Body body: SubmitRecommendation): Response<RecommendationView>

    @GET("v1/recommendations/mine")
    suspend fun mine(): Response<List<RecommendationView>>
}

object CitizenApiClient {
    private val client: OkHttpClient by lazy {
        OkHttpClient.Builder()
            .addInterceptor { chain ->
                val builder = chain.request().newBuilder().header("x-nirapad-client", "native")
                CitizenSessionStore.session?.let { s ->
                    builder.header("Authorization", "Bearer ${s.token}")
                    builder.header("x-csrf-token", s.csrfToken)
                }
                chain.proceed(builder.build())
            }
            .build()
    }

    val api: CitizenApi by lazy {
        Retrofit.Builder()
            .baseUrl(BuildConfig.API_BASE_URL)
            .client(client)
            .addConverterFactory(GsonConverterFactory.create())
            .build()
            .create(CitizenApi::class.java)
    }
}
